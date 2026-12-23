import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { listen } from "@tauri-apps/api/event";
import { check, type Update } from "@tauri-apps/plugin-updater";
import {
  CheckCheck,
  CheckSquare,
  ChevronDown,
  ChevronRight,
  Download,
  FileText,
  Folder as FolderIcon,
  GripVertical,
  Inbox,
  Loader2,
  Mail,
  MailOpen,
  Paperclip,
  Pencil,
  PenSquare,
  Plus,
  RefreshCw,
  Search,
  Send,
  Settings,
  ShieldAlert,
  SlidersHorizontal,
  Square,
  Star,
  Trash2,
  X,
} from "lucide-react";
import {
  batchDeleteMessages,
  batchMoveMessages,
  batchSetSeen,
  deleteAccount,
  deleteDraft,
  deleteMessage,
  getMessageDetail,
  isTauriRuntime,
  listAccounts,
  listAllAttachments,
  listDrafts,
  listFolders,
  listMessages,
  listThreadMessages,
  loadOlderMessages,
  markAllSeen,
  moveMessage,
  openAttachment,
  renameAccount,
  reorderAccounts,
  saveAttachmentAs,
  searchMessages,
  setMessageFlagged,
  setMessageSeen,
  syncAccount,
  type Account,
  type AttachmentListItem,
  type Folder,
  type LocalDraft,
  type MessageDetail,
  type MessageSummary,
  type ThreadItem,
} from "./api/client";
import AddAccountModal from "./components/AddAccountModal";
import ComposeModal, { type ComposeDraft } from "./components/ComposeModal";
import MailReader from "./components/MailReader";
import SettingsModal from "./components/SettingsModal";
import TitleBar from "./components/TitleBar";
import UpdateModal from "./components/UpdateModal";
import { formatDateTime } from "./utils/mailHtml";

type ViewTarget =
  | { scope: "all_inboxes"; title: string }
  | { scope: "flagged"; title: string }
  | { scope: "drafts"; title: string }
  | { scope: "attachments"; title: string }
  | {
      scope: "folder";
      accountId: string;
      folderId: number;
      title: string;
    };

function formatShortDate(ts: number): string {
  if (!ts) return "";
  const d = new Date(ts * 1000);
  const now = new Date();
  const sameDay =
    d.getFullYear() === now.getFullYear() &&
    d.getMonth() === now.getMonth() &&
    d.getDate() === now.getDate();
  if (sameDay) {
    return d.toLocaleTimeString("zh-CN", {
      hour: "2-digit",
      minute: "2-digit",
    });
  }
  return d.toLocaleDateString("zh-CN", { month: "2-digit", day: "2-digit" });
}

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

function renderFolderIcon(role: string) {
  switch (role) {
    case "inbox":
      return <Inbox className="h-4 w-4 shrink-0" />;
    case "sent":
      return <Send className="h-4 w-4 shrink-0" />;
    case "drafts":
      return <FileText className="h-4 w-4 shrink-0" />;
    case "trash":
      return <Trash2 className="h-4 w-4 shrink-0" />;
    case "junk":
      return <ShieldAlert className="h-4 w-4 shrink-0" />;
    default:
      return <FolderIcon className="h-4 w-4 shrink-0" />;
  }
}

const SIDEBAR_DEFAULT_WIDTH = 240;
const SIDEBAR_MIN_WIDTH = 180;
const SIDEBAR_MAX_WIDTH = 380;
const LIST_DEFAULT_WIDTH = 352;
const LIST_MIN_WIDTH = 260;
const LIST_MAX_WIDTH = 520;
const READER_MIN_WIDTH = 360;

export default function App() {
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [folders, setFolders] = useState<Folder[]>([]);
  const [messages, setMessages] = useState<MessageSummary[]>([]);
  const [allAttachments, setAllAttachments] = useState<AttachmentListItem[]>(
    []
  );
  const [drafts, setDrafts] = useState<LocalDraft[]>([]);
  const [view, setView] = useState<ViewTarget>({
    scope: "all_inboxes",
    title: "所有收件箱",
  });
  const [listFilter, setListFilter] = useState<"all" | "unread" | "attachments">(
    "all"
  );
  const [multiSelectMode, setMultiSelectMode] = useState(false);
  const [selectedIds, setSelectedIds] = useState<Set<number>>(new Set());
  const [batchBusy, setBatchBusy] = useState(false);

  const [searchQuery, setSearchQuery] = useState("");
  const [searching, setSearching] = useState(false);
  const [searchRevision, setSearchRevision] = useState(0);
  const searchInputRef = useRef<HTMLInputElement>(null);

  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [detail, setDetail] = useState<MessageDetail | null>(null);
  const [threadItems, setThreadItems] = useState<ThreadItem[]>([]);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detailError, setDetailError] = useState<string | null>(null);

  const [syncing, setSyncing] = useState(false);
  const [loadingOlder, setLoadingOlder] = useState(false);
  const [statusToast, setStatusToast] = useState<string | null>(null);
  const notifyAudioRef = useRef<HTMLAudioElement | null>(null);
  const lastSoundTsRef = useRef<number>(0);

  const [notifySoundEnabled, setNotifySoundEnabled] = useState<boolean>(() => {
    try {
      return localStorage.getItem("hubmail_notify_sound") !== "false";
    } catch {
      return true;
    }
  });
  const notifySoundEnabledRef = useRef(notifySoundEnabled);
  notifySoundEnabledRef.current = notifySoundEnabled;

  const handleChangeNotifySoundEnabled = (next: boolean) => {
    setNotifySoundEnabled(next);
    try {
      localStorage.setItem("hubmail_notify_sound", String(next));
    } catch {
      // 忽略存储异常
    }
  };

  const playNotifySound = useCallback(() => {
    if (!notifySoundEnabledRef.current) return;
    const now = Date.now();
    if (now - lastSoundTsRef.current < 1500) return;
    lastSoundTsRef.current = now;
    try {
      if (!notifyAudioRef.current) {
        notifyAudioRef.current = new Audio("/tixing.mp3");
      }
      notifyAudioRef.current.currentTime = 0;
      void notifyAudioRef.current.play().catch(() => {});
    } catch {
      // 忽略音频播放异常
    }
  }, []);
  const [addOpen, setAddOpen] = useState(false);
  const [editingConfigAccount, setEditingConfigAccount] =
    useState<Account | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [availableUpdate, setAvailableUpdate] = useState<Update | null>(null);
  const [composeOpen, setComposeOpen] = useState(false);
  const [composeDraft, setComposeDraft] = useState<ComposeDraft | null>(null);
  const [listLimit, setListLimit] = useState(300);
  const [autoLoadRemoteImages, setAutoLoadRemoteImages] = useState<boolean>(
    () => {
      try {
        const raw = localStorage.getItem("hubmail_auto_load_remote_images");
        return raw === "true";
      } catch {
        return false;
      }
    }
  );
  const [mailSignature, setMailSignature] = useState<string>(() => {
    try {
      return localStorage.getItem("hubmail_mail_signature") ?? "";
    } catch {
      return "";
    }
  });
  const [accountSignatures, setAccountSignatures] = useState<
    Record<string, string>
  >(() => {
    try {
      const raw = localStorage.getItem("hubmail_account_signatures");
      return raw ? (JSON.parse(raw) as Record<string, string>) : {};
    } catch {
      return {};
    }
  });
  const [contextMenu, setContextMenu] = useState<{
    x: number;
    y: number;
    msg: MessageSummary;
  } | null>(null);
  const [sidebarWidth, setSidebarWidth] = useState<number>(() => {
    try {
      const raw = localStorage.getItem("hubmail_layout_widths");
      if (raw) {
        const parsed = JSON.parse(raw) as { sidebar?: number };
        if (typeof parsed.sidebar === "number") {
          return Math.min(
            Math.max(parsed.sidebar, SIDEBAR_MIN_WIDTH),
            SIDEBAR_MAX_WIDTH
          );
        }
      }
    } catch {
      // 忽略存储异常
    }
    return SIDEBAR_DEFAULT_WIDTH;
  });
  const [listWidth, setListWidth] = useState<number>(() => {
    try {
      const raw = localStorage.getItem("hubmail_layout_widths");
      if (raw) {
        const parsed = JSON.parse(raw) as { list?: number };
        if (typeof parsed.list === "number") {
          return Math.min(
            Math.max(parsed.list, LIST_MIN_WIDTH),
            LIST_MAX_WIDTH
          );
        }
      }
    } catch {
      // 忽略存储异常
    }
    return LIST_DEFAULT_WIDTH;
  });
  const [resizingPane, setResizingPane] = useState<"sidebar" | "list" | null>(
    null
  );
  const sidebarWidthRef = useRef(sidebarWidth);
  sidebarWidthRef.current = sidebarWidth;
  const listWidthRef = useRef(listWidth);
  listWidthRef.current = listWidth;

  const persistLayoutWidths = (nextSidebar: number, nextList: number) => {
    try {
      localStorage.setItem(
        "hubmail_layout_widths",
        JSON.stringify({ sidebar: nextSidebar, list: nextList })
      );
    } catch {
      // 忽略存储异常
    }
  };

  const handleStartResize = (
    pane: "sidebar" | "list",
    e: React.PointerEvent
  ) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const startX = e.clientX;
    const initialSidebar = sidebarWidthRef.current;
    const initialList = listWidthRef.current;
    setResizingPane(pane);
    document.body.style.cursor = "col-resize";
    document.body.style.userSelect = "none";

    const onMove = (moveEvent: PointerEvent) => {
      const delta = moveEvent.clientX - startX;
      const winW = window.innerWidth;
      if (pane === "sidebar") {
        const dynamicMax = Math.max(
          SIDEBAR_MIN_WIDTH,
          Math.min(SIDEBAR_MAX_WIDTH, winW - listWidthRef.current - READER_MIN_WIDTH)
        );
        const clamped = Math.round(
          Math.min(Math.max(initialSidebar + delta, SIDEBAR_MIN_WIDTH), dynamicMax)
        );
        setSidebarWidth(clamped);
      } else {
        const dynamicMax = Math.max(
          LIST_MIN_WIDTH,
          Math.min(LIST_MAX_WIDTH, winW - sidebarWidthRef.current - READER_MIN_WIDTH)
        );
        const clamped = Math.round(
          Math.min(Math.max(initialList + delta, LIST_MIN_WIDTH), dynamicMax)
        );
        setListWidth(clamped);
      }
    };

    const onEnd = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onEnd);
      window.removeEventListener("pointercancel", onEnd);
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
      setResizingPane(null);
      persistLayoutWidths(sidebarWidthRef.current, listWidthRef.current);
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onEnd);
    window.addEventListener("pointercancel", onEnd);
  };

  const detailRequestSeqRef = useRef(0);
  const listRequestSeqRef = useRef(0);
  const searchRequestSeqRef = useRef(0);
  const viewRef = useRef<ViewTarget>(view);
  viewRef.current = view;
  const searchQueryRef = useRef(searchQuery);
  searchQueryRef.current = searchQuery;
  const selectedIdRef = useRef<number | null>(selectedId);
  selectedIdRef.current = selectedId;
  const folderAutoSyncTsRef = useRef<Record<number, number>>({});

  const handleChangeAutoLoadRemoteImages = (next: boolean) => {
    setAutoLoadRemoteImages(next);
    try {
      localStorage.setItem("hubmail_auto_load_remote_images", String(next));
    } catch {
      // 忽略存储异常
    }
  };

  const handleChangeMailSignature = (next: string) => {
    setMailSignature(next);
    try {
      localStorage.setItem("hubmail_mail_signature", next);
    } catch {
      // 忽略存储异常
    }
  };

  const handleChangeAccountSignatures = (next: Record<string, string>) => {
    setAccountSignatures(next);
    try {
      localStorage.setItem("hubmail_account_signatures", JSON.stringify(next));
    } catch {
      // 忽略存储异常
    }
  };
  const [collapsedAccounts, setCollapsedAccounts] = useState<
    Record<string, boolean>
  >(() => {
    try {
      const raw = localStorage.getItem("email_client_collapsed_accounts");
      return raw ? (JSON.parse(raw) as Record<string, boolean>) : {};
    } catch {
      return {};
    }
  });
  const [editingAccountId, setEditingAccountId] = useState<string | null>(null);
  const [editingName, setEditingName] = useState("");
  const [draggingAccountId, setDraggingAccountId] = useState<string | null>(
    null
  );
  const [dragGhostPos, setDragGhostPos] = useState<{
    x: number;
    y: number;
    width: number;
  } | null>(null);
  const [dragDropTarget, setDragDropTarget] = useState<{
    accountId: string;
    position: "before" | "after";
  } | null>(null);
  const accountRowRefs = useRef<Record<string, HTMLDivElement | null>>({});
  const accountsRef = useRef<Account[]>([]);
  accountsRef.current = accounts;

  const handleStartRename = (acc: Account) => {
    setEditingAccountId(acc.id);
    setEditingName(acc.displayName);
  };

  const handleCommitRename = async (acc: Account) => {
    const nextName = editingName.trim() || acc.email;
    setEditingAccountId(null);
    if (nextName === acc.displayName) return;
    setAccounts((prev) =>
      prev.map((a) =>
        a.id === acc.id ? { ...a, displayName: nextName } : a
      )
    );
    if (view.scope === "folder" && view.accountId === acc.id) {
      const folderName =
        folders.find((f) => f.id === view.folderId)?.name ?? "";
      setView({
        ...view,
        title: `${nextName} · ${folderName}`,
      });
    }
    try {
      await renameAccount(acc.id, nextName);
      showToast(`已更新显示名称为「${nextName}」`);
    } catch (err) {
      showToast(`修改名称失败：${String(err)}`);
      void refreshSidebar();
    }
  };

  const commitReorder = async (
    sourceId: string,
    targetAccountId: string,
    position: "before" | "after"
  ) => {
    if (sourceId === targetAccountId) return;
    const current = accountsRef.current;
    const fromIdx = current.findIndex((a) => a.id === sourceId);
    if (fromIdx === -1) return;

    const reordered = [...current];
    const [moved] = reordered.splice(fromIdx, 1);
    const targetIdx = reordered.findIndex((a) => a.id === targetAccountId);
    if (targetIdx === -1) return;

    const insertIdx = position === "before" ? targetIdx : targetIdx + 1;
    reordered.splice(insertIdx, 0, moved);
    setAccounts(reordered);

    try {
      await reorderAccounts(reordered.map((a) => a.id));
    } catch (err) {
      showToast(`保存排序失败：${String(err)}`);
      void refreshSidebar();
    }
  };

  // 基于 Pointer Events 的拖拽排序（带跟随鼠标的悬浮预览卡片与精确上下插入线）
  const handleAccountPointerDown = (
    e: React.PointerEvent,
    sourceId: string
  ) => {
    if (e.button !== 0 || editingAccountId === sourceId) return;
    const startY = e.clientY;
    const sourceEl = accountRowRefs.current[sourceId];
    const sourceRect = sourceEl?.getBoundingClientRect();
    const offsetX = sourceRect ? e.clientX - sourceRect.left : 20;
    const offsetY = sourceRect ? e.clientY - sourceRect.top : 14;
    const ghostWidth = sourceRect ? sourceRect.width : 210;

    let active = false;
    let currentTarget: {
      accountId: string;
      position: "before" | "after";
    } | null = null;

    const findTargetAtY = (
      clientY: number
    ): { accountId: string; position: "before" | "after" } | null => {
      const list = accountsRef.current;
      if (list.length === 0) return null;
      let firstRect: DOMRect | null = null;
      let lastRect: DOMRect | null = null;

      for (const acc of list) {
        const el = accountRowRefs.current[acc.id];
        if (!el) continue;
        const rect = el.getBoundingClientRect();
        if (!firstRect) firstRect = rect;
        lastRect = rect;
        if (clientY >= rect.top && clientY <= rect.bottom) {
          const mid = rect.top + rect.height / 2;
          return {
            accountId: acc.id,
            position: clientY < mid ? "before" : "after",
          };
        }
      }

      if (firstRect && clientY < firstRect.top) {
        return { accountId: list[0].id, position: "before" };
      }
      if (lastRect && clientY > lastRect.bottom) {
        return { accountId: list[list.length - 1].id, position: "after" };
      }
      return null;
    };

    const onMove = (moveEvent: PointerEvent) => {
      if (!active && Math.abs(moveEvent.clientY - startY) > 5) {
        active = true;
        setDraggingAccountId(sourceId);
        document.body.style.userSelect = "none";
        document.body.style.cursor = "grabbing";
      }
      if (!active) return;

      setDragGhostPos({
        x: moveEvent.clientX - offsetX,
        y: moveEvent.clientY - offsetY,
        width: ghostWidth,
      });

      const hit = findTargetAtY(moveEvent.clientY);
      if (
        hit?.accountId !== currentTarget?.accountId ||
        hit?.position !== currentTarget?.position
      ) {
        currentTarget = hit;
        setDragDropTarget(hit);
      }
    };

    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
      document.body.style.userSelect = "";
      document.body.style.cursor = "";
      if (active) {
        setDraggingAccountId(null);
        setDragGhostPos(null);
        setDragDropTarget(null);
        if (currentTarget && currentTarget.accountId !== sourceId) {
          void commitReorder(
            sourceId,
            currentTarget.accountId,
            currentTarget.position
          );
        }
      }
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
  };

  const toggleAccountCollapse = (accountId: string) => {
    setCollapsedAccounts((prev) => {
      const next = { ...prev, [accountId]: !prev[accountId] };
      try {
        localStorage.setItem(
          "email_client_collapsed_accounts",
          JSON.stringify(next)
        );
      } catch {
        // 忽略存储配额异常
      }
      return next;
    });
  };

  const displayedMessages = useMemo(() => {
    if (listFilter === "unread") {
      return messages.filter((m) => !m.isSeen);
    }
    if (listFilter === "attachments") {
      return messages.filter((m) => m.hasAttachments);
    }
    return messages;
  }, [messages, listFilter]);

  const listParentRef = useRef<HTMLDivElement>(null);

  const rowVirtualizer = useVirtualizer({
    count: displayedMessages.length,
    getScrollElement: () => listParentRef.current,
    estimateSize: () => 86,
    overscan: 8,
  });

  const showToast = useCallback((msg: string) => {
    setStatusToast(msg);
    setTimeout(() => {
      setStatusToast((cur) => (cur === msg ? null : cur));
    }, 3500);
  }, []);

  const refreshDrafts = useCallback(async () => {
    if (!isTauriRuntime()) return;
    try {
      const list = await listDrafts();
      setDrafts(list);
    } catch {
      // 忽略草稿读取异常
    }
  }, []);

  const refreshSidebar = useCallback(async () => {
    if (!isTauriRuntime()) return;
    const [accs, flds] = await Promise.all([listAccounts(), listFolders()]);
    setAccounts(accs);
    setFolders(flds);
    void refreshDrafts();
  }, [refreshDrafts]);

  const isSameViewTarget = (a: ViewTarget, b: ViewTarget): boolean => {
    if (a.scope !== b.scope) return false;
    if (a.scope === "folder" && b.scope === "folder") {
      return a.accountId === b.accountId && a.folderId === b.folderId;
    }
    return true;
  };

  const refreshMessages = useCallback(
    async (target: ViewTarget, customLimit?: number): Promise<number> => {
      if (!isTauriRuntime()) return 0;
      const reqSeq = ++listRequestSeqRef.current;
      if (target.scope === "attachments") {
        const atts = await listAllAttachments(200);
        if (
          reqSeq !== listRequestSeqRef.current ||
          !isSameViewTarget(viewRef.current, target)
        ) {
          return 0;
        }
        setAllAttachments(atts);
        return atts.length;
      }
      if (target.scope === "drafts") {
        await refreshDrafts();
        return 0;
      }
      const effectiveLimit = customLimit ?? listLimit;
      const list = await listMessages(
        target.scope === "folder"
          ? {
              scope: "folder",
              accountId: target.accountId,
              folderId: target.folderId,
              limit: effectiveLimit,
            }
          : { scope: target.scope, limit: effectiveLimit }
      );
      if (
        reqSeq !== listRequestSeqRef.current ||
        !isSameViewTarget(viewRef.current, target) ||
        searchQueryRef.current.trim().length > 0
      ) {
        return 0;
      }
      setMessages(list);
      return list.length;
    },
    [listLimit, refreshDrafts]
  );

  useEffect(() => {
    setListLimit(300);
    setMultiSelectMode(false);
    setSelectedIds(new Set());
  }, [view]);

  // 筛选条件或搜索范围变化时自动清理不可见选中项，防止批量操作误伤隐藏邮件
  useEffect(() => {
    setSelectedIds((prev) => {
      if (prev.size === 0) return prev;
      const visible = new Set(displayedMessages.map((m) => m.id));
      let changed = false;
      const next = new Set<number>();
      for (const id of prev) {
        if (visible.has(id)) next.add(id);
        else changed = true;
      }
      return changed ? next : prev;
    });
  }, [displayedMessages]);

  useEffect(() => {
    void refreshSidebar();
  }, [refreshSidebar]);

  // 启动 5 秒后后台静默检查更新（失败不打扰；写信中不弹出）
  useEffect(() => {
    if (!isTauriRuntime()) return;
    const timer = window.setTimeout(() => {
      void check()
        .then((update) => {
          if (update) {
            setAvailableUpdate(update);
          }
        })
        .catch(() => {
          // 静默检更失败不弹窗打扰用户
        });
    }, 5000);
    return () => window.clearTimeout(timer);
  }, []);

  useEffect(() => {
    if (searchQuery.trim()) return;
    void refreshMessages(view);
  }, [view, searchQuery, refreshMessages]);

  // Ctrl+K 快捷键聚焦全文搜索框
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        if (document.querySelector('[aria-modal="true"]')) return;
        searchInputRef.current?.focus();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  // 防抖执行 FTS5 全文搜索
  useEffect(() => {
    const q = searchQuery.trim();
    const searchSeq = ++searchRequestSeqRef.current;
    // 搜索关键词变化时立即清空已勾选项，避免防抖等待期间批量操作作用于旧列表
    setSelectedIds((prev) => (prev.size > 0 ? new Set() : prev));
    if (!isTauriRuntime() || !q) {
      setSearching(false);
      return;
    }
    setSearching(true);
    const timer = setTimeout(() => {
      void searchMessages(
        q,
        view.scope === "folder" ? view.accountId : undefined,
        100
      )
        .then((res) => {
          // 仅校验独立搜索序号与当前搜索词，不受后台同步刷新 listRequestSeqRef 干扰
          if (
            searchSeq !== searchRequestSeqRef.current ||
            searchQueryRef.current.trim() !== q
          ) {
            return;
          }
          setMessages(res);
        })
        .catch((err) => {
          if (searchSeq !== searchRequestSeqRef.current) return;
          // 搜索失败时必须清空旧列表，防止旧收件箱留在搜索结果区被误操作
          setMessages([]);
          showToast(`搜索失败：${String(err)}`);
        })
        .finally(() => {
          if (searchSeq === searchRequestSeqRef.current) {
            setSearching(false);
          }
        });
    }, 220);
    return () => clearTimeout(timer);
  }, [searchQuery, view, searchRevision, showToast]);

  const refreshMessagesRef = useRef(refreshMessages);
  refreshMessagesRef.current = refreshMessages;

  // 常驻监听 Rust 后台新邮件推送事件（整个生命周期只注册一次，避免切换文件夹或搜索时漏掉提醒）
  useEffect(() => {
    if (!isTauriRuntime()) return;
    let unlisten: (() => void) | null = null;
    void listen<{
      accountId: string;
      accountEmail: string;
      accountName: string;
      newMessages: number;
      latestFrom: string | null;
      latestSubject: string | null;
    }>("mail-updated", (event) => {
      const { newMessages, accountName, accountEmail, latestSubject } =
        event.payload;
      void refreshSidebar();
      if (!searchQueryRef.current.trim()) {
        void refreshMessagesRef.current(viewRef.current);
      }
      if (newMessages > 0) {
        playNotifySound();
        const displayAcc = accountName || accountEmail;
        showToast(
          latestSubject
            ? `${displayAcc} 收到新邮件：${latestSubject}`
            : `${displayAcc} 收到 ${newMessages} 封新邮件`
        );
      }
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, [refreshSidebar, showToast, playNotifySound]);

  // 切换到“已发送”等非收件箱文件夹时，自动静默同步一次该文件夹（8 秒内不重复拉取）
  useEffect(() => {
    if (!isTauriRuntime() || view.scope !== "folder") return;
    const f = folders.find((item) => item.id === view.folderId);
    if (!f || f.role === "inbox") return;
    const now = Date.now();
    const lastTs = folderAutoSyncTsRef.current[f.id] ?? 0;
    if (now - lastTs < 8_000) return;
    folderAutoSyncTsRef.current[f.id] = now;
    void syncAccount(view.accountId, view.folderId)
      .then(async (res) => {
        if (res.newMessages > 0) {
          await refreshSidebar();
          if (!searchQueryRef.current.trim()) {
            await refreshMessagesRef.current(viewRef.current);
          }
        }
      })
      .catch(() => {});
  }, [view, folders, refreshSidebar]);

  // 收件箱已由 Rust 后台复用长连接（零重复 LOGIN）实时值守；
  // 仅在窗口重新聚焦且距离上次兜底同步超过 5 分钟时轻度补扫一次，彻底避免多账号高频登录触发邮局限流
  useEffect(() => {
    if (!isTauriRuntime() || accounts.length === 0) return;
    let lastFocusSync = Date.now();

    const onFocus = () => {
      const now = Date.now();
      if (now - lastFocusSync > 5 * 60_000) {
        lastFocusSync = now;
        void syncAccount()
          .then(async (res) => {
            if (res.newMessages > 0) {
              await refreshSidebar();
              if (!searchQuery.trim()) await refreshMessages(view);
              playNotifySound();
              showToast(`收到 ${res.newMessages} 封新邮件`);
            }
          })
          .catch(() => {});
      }
    };
    window.addEventListener("focus", onFocus);
    return () => {
      window.removeEventListener("focus", onFocus);
    };
  }, [accounts.length, view, searchQuery, refreshSidebar, refreshMessages, showToast, playNotifySound]);

  const handleSync = async () => {
    if (!isTauriRuntime() || accounts.length === 0) return;
    setSyncing(true);
    try {
      const res =
        view.scope === "folder"
          ? await syncAccount(view.accountId, view.folderId)
          : await syncAccount();
      await refreshSidebar();
      if (!searchQuery.trim()) await refreshMessages(view);
      if (res.errors.length > 0) {
        showToast(
          `同步完成（新增 ${res.newMessages} 封），部分失败：${res.errors[0]}`
        );
      } else {
        showToast(
          res.newMessages > 0
            ? `同步完成，新增 ${res.newMessages} 封邮件`
            : "已是最新邮件"
        );
      }
    } catch (err) {
      showToast(`同步失败：${String(err)}`);
    } finally {
      setSyncing(false);
    }
  };

  const loadMessageById = useCallback(
    async (messageId: number, markReadInList = true) => {
      const reqId = ++detailRequestSeqRef.current;
      setSelectedId(messageId);
      setDetailError(null);
      setDetailLoading(true);
      try {
        const [d, thread] = await Promise.all([
          getMessageDetail(messageId),
          listThreadMessages(messageId),
        ]);
        // 丢弃过期请求响应，防止快速切换邮件时慢响应覆盖当前阅读区
        if (detailRequestSeqRef.current !== reqId) return;
        setDetail(d);
        setThreadItems(thread);
        if (markReadInList) {
          setMessages((prev) =>
            prev.map((m) => (m.id === messageId ? { ...m, isSeen: true } : m))
          );
          void refreshSidebar();
        }
      } catch (err) {
        if (detailRequestSeqRef.current !== reqId) return;
        setDetail(null);
        setThreadItems([]);
        setDetailError(String(err));
      } finally {
        if (detailRequestSeqRef.current === reqId) {
          setDetailLoading(false);
        }
      }
    },
    [refreshSidebar, refreshMessages, view, searchQuery]
  );

  // 点击右下角新邮件弹窗后，恢复主窗口并直接定位打开对应的新邮件
  useEffect(() => {
    if (!isTauriRuntime()) return;
    let unlisten: (() => void) | null = null;
    void listen<{
      messageId: number | null;
      accountId: string | null;
    }>("open-mail-from-popup", (event) => {
      const targetMsgId = event.payload?.messageId ?? null;
      const inboxView: ViewTarget = {
        scope: "all_inboxes",
        title: "所有收件箱",
      };
      setSearchQuery("");
      setListFilter("all");
      setMultiSelectMode(false);
      setSelectedIds(new Set());
      setView(inboxView);
      void refreshSidebar();
      void refreshMessagesRef.current(inboxView).then(() => {
        if (targetMsgId) {
          void loadMessageById(targetMsgId, true);
        }
      });
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, [refreshSidebar, loadMessageById]);

  const handleToggleSeen = async (id: number, nextSeen: boolean) => {
    const prevSeen = !nextSeen;
    setMessages((prev) =>
      prev.map((m) => (m.id === id ? { ...m, isSeen: nextSeen } : m))
    );
    setDetail((prev) =>
      prev && prev.id === id ? { ...prev, isSeen: nextSeen } : prev
    );
    try {
      await setMessageSeen(id, nextSeen);
      void refreshSidebar();
    } catch (err) {
      setMessages((prev) =>
        prev.map((m) => (m.id === id ? { ...m, isSeen: prevSeen } : m))
      );
      setDetail((prev) =>
        prev && prev.id === id ? { ...prev, isSeen: prevSeen } : prev
      );
      showToast(`已读状态同步失败，已恢复原状态：${String(err)}`);
    }
  };

  const handleToggleFlagged = async (id: number, nextFlagged: boolean) => {
    const prevFlagged = !nextFlagged;
    setMessages((prev) =>
      prev.map((m) => (m.id === id ? { ...m, isFlagged: nextFlagged } : m))
    );
    setDetail((prev) =>
      prev && prev.id === id ? { ...prev, isFlagged: nextFlagged } : prev
    );
    try {
      await setMessageFlagged(id, nextFlagged);
    } catch (err) {
      setMessages((prev) =>
        prev.map((m) => (m.id === id ? { ...m, isFlagged: prevFlagged } : m))
      );
      setDetail((prev) =>
        prev && prev.id === id ? { ...prev, isFlagged: prevFlagged } : prev
      );
      showToast(`星标状态同步失败，已恢复原状态：${String(err)}`);
    }
  };

  const handleOpenComposeNew = () => {
    if (accounts.length === 0) {
      showToast("请先添加至少一个邮箱账号");
      setAddOpen(true);
      return;
    }
    setComposeDraft({
      mode: "new",
      accountId: view.scope === "folder" ? view.accountId : accounts[0].id,
    });
    setComposeOpen(true);
  };

  const extractQuoteBody = (d: MessageDetail): string => {
    if (d.textPlain && d.textPlain.trim()) return d.textPlain.trim();
    if (d.textHtml) {
      const doc = new DOMParser().parseFromString(d.textHtml, "text/html");
      doc
        .querySelectorAll("style, script, head, title, noscript")
        .forEach((el) => el.remove());
      return (doc.body.textContent ?? "")
        .replace(/\n{3,}/g, "\n\n")
        .trim();
    }
    return "";
  };

  const handleLoadOlder = async () => {
    if (view.scope !== "folder" || loadingOlder) return;
    const originView = view;
    setLoadingOlder(true);
    try {
      const prevCount = messages.length;
      const nextLimit = listLimit + 100;
      setListLimit(nextLimit);
      const added = await loadOlderMessages(originView.folderId, 50);
      await refreshSidebar();
      // 若等待期间用户已切换至其他文件夹、星标页或搜索模式，不再用旧文件夹数据覆盖当前列表
      if (
        !isSameViewTarget(viewRef.current, originView) ||
        searchQueryRef.current.trim().length > 0
      ) {
        return;
      }
      const latestCount = await refreshMessages(originView, nextLimit);
      if (
        !isSameViewTarget(viewRef.current, originView) ||
        searchQueryRef.current.trim().length > 0
      ) {
        return;
      }
      if (added > 0) {
        showToast(`已从服务器向前加载 ${added} 封更早邮件`);
      } else if (latestCount > prevCount) {
        showToast(`已展开更多本地历史邮件（当前共显示 ${latestCount} 封）`);
      } else {
        showToast("已展示全部本地及服务端历史邮件");
      }
    } catch (err) {
      showToast(`加载历史邮件失败：${String(err)}`);
    } finally {
      setLoadingOlder(false);
    }
  };

  const extractPureEmail = (addr: string): string => {
    const angle = addr.match(/<([^<>]+)>/);
    return (angle ? angle[1] : addr).trim().toLowerCase();
  };

  const formatAddressForCompose = (addr: string): string => {
    const trimmed = addr.trim();
    const match = trimmed.match(/^(.*)<([^<>]+)>$/);
    if (!match) return trimmed;
    const rawName = match[1].trim();
    const email = match[2].trim();
    if (!rawName) return email;
    const alreadyQuoted =
      rawName.length >= 2 && rawName.startsWith('"') && rawName.endsWith('"');
    if (!alreadyQuoted && /[,;，；"]/.test(rawName)) {
      const escaped = rawName.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
      return `"${escaped}" <${email}>`;
    }
    return `${rawName} <${email}>`;
  };

  const handleReply = (d: MessageDetail, replyAll: boolean) => {
    const subj = d.subject.toLowerCase().startsWith("re:")
      ? d.subject
      : `Re: ${d.subject}`;
    const replyTarget = formatAddressForCompose(d.replyTo || d.fromAddr);
    const ownEmail =
      accounts.find((a) => a.id === d.accountId)?.email.trim().toLowerCase() ?? "";
    const targetEmail = extractPureEmail(replyTarget);
    const ccList = replyAll
      ? (() => {
          const seenEmails = new Set<string>();
          if (targetEmail) seenEmails.add(targetEmail);
          if (ownEmail) seenEmails.add(ownEmail);
          const list: string[] = [];
          for (const addr of [...d.to, ...d.cc]) {
            const pure = extractPureEmail(addr);
            if (!pure || seenEmails.has(pure)) continue;
            seenEmails.add(pure);
            list.push(formatAddressForCompose(addr));
          }
          return list.join(", ");
        })()
      : "";
    const ancestorRefs = Array.from(
      new Set([
        ...(d.references ?? []).filter((r) => r && r.trim().length > 0),
        ...(d.messageId && d.messageId.trim().length > 0 ? [d.messageId] : []),
      ])
    ).join(" ");
    setComposeDraft({
      mode: replyAll ? "reply_all" : "reply",
      accountId: d.accountId,
      to: replyTarget,
      cc: ccList,
      subject: subj,
      initialText: "",
      quotedHtml: d.textHtml,
      quotedPlain: extractQuoteBody(d),
      quotedMeta: {
        label: "原始邮件",
        from: `${d.fromName} <${d.fromAddr}>`,
        date: formatDateTime(d.dateTs),
        subject: d.subject,
      },
      inReplyTo: d.messageId,
      references: ancestorRefs || d.messageId,
    });
    setComposeOpen(true);
  };

  const handleForward = (d: MessageDetail) => {
    const subj = d.subject.toLowerCase().startsWith("fwd:")
      ? d.subject
      : `Fwd: ${d.subject}`;
    const cachedPaths = d.attachments
      .map((a) => a.savedPath)
      .filter((p): p is string => Boolean(p && p.trim()));
    const uncachedNames = d.attachments
      .filter((a) => !a.savedPath)
      .map((a) => a.filename);
    setComposeDraft({
      mode: "forward",
      accountId: d.accountId,
      to: "",
      subject: subj,
      initialText: "",
      initialAttachments: cachedPaths,
      quotedHtml: d.textHtml,
      quotedPlain: extractQuoteBody(d),
      quotedMeta: {
        label: "转发邮件",
        from: `${d.fromName} <${d.fromAddr}>`,
        date: formatDateTime(d.dateTs),
        subject: d.subject,
      },
      forwardAttachmentsHint:
        uncachedNames.length > 0
          ? `原邮件中以下附件未缓存，未能自动带入：${uncachedNames.join("、")}。`
          : cachedPaths.length > 0
            ? `已自动附带原邮件的 ${cachedPaths.length} 个附件（可在底部附件栏按需移除）。`
            : null,
    });
    setComposeOpen(true);
  };

  const handleOpenDraft = (d: LocalDraft) => {
    const mode =
      d.mode === "reply" || d.mode === "reply_all" || d.mode === "forward"
        ? d.mode
        : "new";
    let quotedMeta: ComposeDraft["quotedMeta"] = null;
    if (d.quotedMetaJson) {
      try {
        quotedMeta = JSON.parse(d.quotedMetaJson) as ComposeDraft["quotedMeta"];
      } catch {
        quotedMeta = null;
      }
    }
    setComposeDraft({
      draftId: d.id,
      mode,
      accountId: d.accountId || accounts[0]?.id,
      to: d.toText,
      cc: d.ccText,
      bcc: d.bccText,
      subject: d.subject,
      initialHtml: d.bodyHtml || null,
      initialText: d.bodyPlain,
      initialAttachments: d.attachments,
      quotedHtml: d.quotedHtml,
      quotedPlain: d.quotedPlain,
      quotedMeta,
      inReplyTo: d.inReplyTo,
      references: d.referencesHeader,
    });
    setComposeOpen(true);
  };

  const handleDeleteDraftItem = async (draftId: string) => {
    try {
      await deleteDraft(draftId);
      setDrafts((prev) => prev.filter((d) => d.id !== draftId));
      showToast("草稿已删除");
    } catch (err) {
      showToast(`删除草稿失败：${String(err)}`);
    }
  };

  const handleMarkAllSeen = async () => {
    if (view.scope === "attachments" || view.scope === "drafts") return;
    if (searching) {
      showToast("正在检索匹配邮件，请等待检索完成后再操作");
      return;
    }
    setBatchBusy(true);
    try {
      // 在搜索或筛选视图下，仅将当前可见结果中的未读邮件标为已读，避免误操作隐藏邮件
      if (searchQuery.trim() || listFilter !== "all") {
        const visibleUnreadIds = displayedMessages
          .filter((m) => !m.isSeen)
          .map((m) => m.id);
        if (visibleUnreadIds.length === 0) {
          showToast("当前结果中没有未读邮件");
          return;
        }
        await batchSetSeen(visibleUnreadIds, true);
        const idSet = new Set(visibleUnreadIds);
        setMessages((prev) =>
          prev.map((m) => (idSet.has(m.id) ? { ...m, isSeen: true } : m))
        );
        await refreshSidebar();
        showToast(`已将当前结果中的 ${visibleUnreadIds.length} 封未读邮件标为已读`);
        return;
      }

      const apiScope =
        view.scope === "all_inboxes"
          ? "unified_inbox"
          : view.scope === "flagged"
            ? "starred"
            : "folder";
      const requested = new Set(messages.map((m) => m.id));
      const count = await markAllSeen({
        scope: apiScope,
        accountId: view.scope === "folder" ? view.accountId : undefined,
        folderId: view.scope === "folder" ? view.folderId : undefined,
      });
      if (count === 0) {
        showToast("当前视图没有未读邮件");
      } else {
        if (isSameViewTarget(viewRef.current, view) && !searchQueryRef.current.trim()) {
          setMessages((prev) =>
            prev.map((m) => (requested.has(m.id) ? { ...m, isSeen: true } : m))
          );
        }
        await refreshSidebar();
        showToast(`已将 ${count} 封未读邮件全部标为已读`);
      }
    } catch (err) {
      showToast(`全部标为已读失败：${String(err)}`);
    } finally {
      setBatchBusy(false);
    }
  };

  const toggleSelectMessageId = (id: number) => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const handleBatchSeen = async (isSeen: boolean) => {
    if (searching) {
      showToast("正在检索匹配邮件，请等待检索完成后再操作");
      return;
    }
    const visible = new Set(displayedMessages.map((m) => m.id));
    const ids = Array.from(selectedIds).filter((id) => visible.has(id));
    if (ids.length === 0) return;
    setBatchBusy(true);
    try {
      await batchSetSeen(ids, isSeen);
      const idSet = new Set(ids);
      setMessages((prev) =>
        prev.map((m) => (idSet.has(m.id) ? { ...m, isSeen } : m))
      );
      if (detail && idSet.has(detail.id)) {
        setDetail((prev) => (prev ? { ...prev, isSeen } : prev));
      }
      await refreshSidebar();
      showToast(`已批量将 ${ids.length} 封邮件标为${isSeen ? "已读" : "未读"}`);
      setSelectedIds(new Set());
      setMultiSelectMode(false);
    } catch (err) {
      showToast(`批量更新状态失败：${String(err)}`);
    } finally {
      setBatchBusy(false);
    }
  };

  const handleBatchMove = async (targetFolderId: number) => {
    if (searching) {
      showToast("正在检索匹配邮件，请等待检索完成后再操作");
      return;
    }
    const visible = new Set(displayedMessages.map((m) => m.id));
    const ids = Array.from(selectedIds).filter((id) => visible.has(id));
    if (ids.length === 0 || !targetFolderId) return;
    const originView = viewRef.current;
    setBatchBusy(true);
    try {
      const moved = await batchMoveMessages(ids, targetFolderId);
      if (moved === 0) {
        showToast("选中邮件已在目标文件夹中，无需移动");
        setSelectedIds(new Set());
        setMultiSelectMode(false);
        return;
      }
      const idSet = new Set(
        displayedMessages
          .filter((m) => selectedIds.has(m.id) && m.folderId !== targetFolderId)
          .map((m) => m.id)
      );
      // 数量不一致时无法据此猜测哪些 ID 成功，重新读取列表。
      if (moved !== idSet.size) idSet.clear();
      if (isSameViewTarget(viewRef.current, originView) && searchQueryRef.current === searchQuery) {
        if (idSet.size > 0) {
          setMessages((prev) => prev.filter((m) => !idSet.has(m.id)));
        } else if (searchQuery.trim()) {
          setSearchRevision((n) => n + 1);
        } else {
          await refreshMessages(originView);
        }
      }
      if (selectedIdRef.current !== null && idSet.has(selectedIdRef.current)) {
        setSelectedId(null);
        setDetail(null);
        setThreadItems([]);
      }
      await refreshSidebar();
      const targetName =
        folders.find((f) => f.id === targetFolderId)?.name ?? "目标文件夹";
      showToast(`已将 ${moved} 封邮件移动到「${targetName}」`);
      setSelectedIds(new Set());
      setMultiSelectMode(false);
    } catch (err) {
      showToast(`批量移动失败：${String(err)}`);
      if (searchQueryRef.current.trim()) setSearchRevision((n) => n + 1);
      else void refreshMessages(viewRef.current);
      void refreshSidebar();
    } finally {
      setBatchBusy(false);
    }
  };

  const handleBatchDelete = async () => {
    if (searching) {
      showToast("正在检索匹配邮件，请等待检索完成后再操作");
      return;
    }
    const visible = new Set(displayedMessages.map((m) => m.id));
    const ids = Array.from(selectedIds).filter((id) => visible.has(id));
    if (ids.length === 0) return;
    if (!window.confirm(`确定要删除选中的 ${ids.length} 封邮件吗？`)) return;
    setBatchBusy(true);
    try {
      await batchDeleteMessages(ids, false);
      const idSet = new Set(ids);
      setMessages((prev) => prev.filter((m) => !idSet.has(m.id)));
      if (selectedId && idSet.has(selectedId)) {
        setSelectedId(null);
        setDetail(null);
        setThreadItems([]);
      }
      await refreshSidebar();
      showToast(`已批量删除 ${ids.length} 封邮件`);
      setSelectedIds(new Set());
      setMultiSelectMode(false);
    } catch (err) {
      const errText = String(err);
      if (
        errText.includes("TRASH_NOT_FOUND") ||
        errText.includes("PERMANENT_DELETE_CONFIRM_REQUIRED")
      ) {
        const confirmMsg = errText.includes("PERMANENT_DELETE_CONFIRM_REQUIRED")
          ? "选中的部分或全部邮件位于「已删除」文件夹，继续操作将从服务器永久删除且无法恢复，确定永久删除吗？"
          : "部分邮箱未识别到「已删除」文件夹，继续操作将从服务器永久删除选中邮件且无法恢复，确定永久删除吗？";
        if (window.confirm(confirmMsg)) {
          try {
            await batchDeleteMessages(ids, true);
            const idSet = new Set(ids);
            setMessages((prev) => prev.filter((m) => !idSet.has(m.id)));
            if (selectedId && idSet.has(selectedId)) {
              setSelectedId(null);
              setDetail(null);
              setThreadItems([]);
            }
            await refreshSidebar();
            showToast(`已永久删除 ${ids.length} 封邮件`);
            setSelectedIds(new Set());
            setMultiSelectMode(false);
          } catch (err2) {
            showToast(`批量永久删除失败：${String(err2)}`);
          }
        }
      } else {
        showToast(`批量删除失败：${errText}`);
      }
    } finally {
      setBatchBusy(false);
    }
  };

  const handleDeleteMessage = async (id: number) => {
    const originView = viewRef.current;
    try {
      await deleteMessage(id, false);
      if (isSameViewTarget(viewRef.current, originView)) {
        setMessages((prev) => prev.filter((m) => m.id !== id));
      }
      if (selectedIdRef.current === id) {
        setSelectedId(null);
        setDetail(null);
        setThreadItems([]);
      }
      await refreshSidebar();
      showToast("邮件已删除并同步到服务器");
    } catch (err) {
      const errText = String(err);
      if (
        errText.includes("TRASH_NOT_FOUND") ||
        errText.includes("PERMANENT_DELETE_CONFIRM_REQUIRED")
      ) {
        const confirmMsg = errText.includes("PERMANENT_DELETE_CONFIRM_REQUIRED")
          ? "此邮件位于「已删除」文件夹，继续操作将从服务器永久删除且无法恢复，确定永久删除吗？"
          : "未识别到该邮箱的「已删除」文件夹，继续操作将从服务器永久删除此邮件且无法恢复，确定永久删除吗？";
        if (window.confirm(confirmMsg)) {
          try {
            await deleteMessage(id, true);
            if (isSameViewTarget(viewRef.current, originView)) {
              setMessages((prev) => prev.filter((m) => m.id !== id));
            }
            if (selectedIdRef.current === id) {
              setSelectedId(null);
              setDetail(null);
              setThreadItems([]);
            }
            await refreshSidebar();
            showToast("邮件已永久删除");
          } catch (err2) {
            showToast(`永久删除失败：${String(err2)}`);
          }
        }
      } else {
        showToast(`删除失败：${errText}`);
      }
    }
  };

  const handleMoveMessage = async (id: number, targetFolderId: number) => {
    if (messages.some((m) => m.id === id && m.folderId === targetFolderId)) {
      showToast("邮件已在目标文件夹中，无需移动");
      return;
    }
    const originView = viewRef.current;
    try {
      await moveMessage(id, targetFolderId);
      if (isSameViewTarget(viewRef.current, originView) && searchQueryRef.current === searchQuery) {
        setMessages((prev) => prev.filter((m) => m.id !== id));
      }
      if (selectedIdRef.current === id) {
        setSelectedId(null);
        setDetail(null);
        setThreadItems([]);
      }
      await refreshSidebar();
      showToast("邮件已移动到目标文件夹");
    } catch (err) {
      showToast(`移动失败：${String(err)}`);
    }
  };

  const handleDeleteAccount = async (acc: Account) => {
    if (!window.confirm(`确定移除账号 ${acc.email} 及其本地缓存吗？`)) return;
    await deleteAccount(acc.id);
    setSelectedId(null);
    setDetail(null);
    setThreadItems([]);
    const nextView: ViewTarget = { scope: "all_inboxes", title: "所有收件箱" };
    setView(nextView);
    await refreshSidebar();
    await refreshMessages(nextView);
    showToast(`已移除账号 ${acc.email}`);
  };

  const totalInboxUnread = useMemo(
    () =>
      folders
        .filter((f) => f.role === "inbox")
        .reduce((acc, f) => acc + f.unreadCount, 0),
    [folders]
  );

  const foldersByAccount = useMemo(() => {
    const map = new Map<string, Folder[]>();
    for (const f of folders) {
      const list = map.get(f.accountId) ?? [];
      list.push(f);
      map.set(f.accountId, list);
    }
    return map;
  }, [folders]);

  // 点击外部或按 Esc 收起右键菜单
  useEffect(() => {
    if (!contextMenu) return;
    const close = () => setContextMenu(null);
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setContextMenu(null);
    };
    window.addEventListener("click", close);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("click", close);
      window.removeEventListener("keydown", onKey);
    };
  }, [contextMenu]);

  // 常用键盘快捷键：↑/↓ 切换邮件、Delete 删信、R 回复、C 写新邮件
  useEffect(() => {
    const onShortcut = (e: KeyboardEvent) => {
      if (addOpen || settingsOpen || composeOpen) return;
      const target = e.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT" ||
          target.isContentEditable)
      ) {
        return;
      }
      if (e.ctrlKey || e.metaKey || e.altKey) return;

      if (
        (e.key === "ArrowDown" || e.key === "ArrowUp") &&
        displayedMessages.length > 0 &&
        view.scope !== "attachments" &&
        view.scope !== "drafts"
      ) {
        e.preventDefault();
        const curIdx = displayedMessages.findIndex((m) => m.id === selectedId);
        const nextIdx =
          e.key === "ArrowDown"
            ? curIdx < 0
              ? 0
              : Math.min(curIdx + 1, displayedMessages.length - 1)
            : curIdx <= 0
              ? 0
              : curIdx - 1;
        const targetMsg = displayedMessages[nextIdx];
        if (targetMsg && targetMsg.id !== selectedId) {
          void loadMessageById(targetMsg.id, true);
        }
      } else if (e.key === "Delete" && selectedId && detail?.id === selectedId) {
        e.preventDefault();
        void handleDeleteMessage(selectedId);
      } else if (
        (e.key === "r" || e.key === "R") &&
        detail &&
        detail.id === selectedId
      ) {
        e.preventDefault();
        handleReply(detail, false);
      } else if (e.key === "c" || e.key === "C") {
        e.preventDefault();
        handleOpenComposeNew();
      }
    };
    window.addEventListener("keydown", onShortcut);
    return () => window.removeEventListener("keydown", onShortcut);
  });

  const activeDetailAccountFolders = useMemo(() => {
    if (!detail) return [];
    return foldersByAccount.get(detail.accountId) ?? [];
  }, [detail, foldersByAccount]);

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden bg-slate-50 text-slate-900">
      {/* 自定义无边框顶部标题栏 */}
      <TitleBar />

      {/* 主体三栏工作区 */}
      <div className="flex min-h-0 flex-1 overflow-hidden">
      {/* 左侧栏 */}
      <aside
        style={{ width: `${sidebarWidth}px` }}
        className="flex shrink-0 flex-col bg-slate-50/80"
      >
        <div className="flex items-center gap-2 p-3">
          <button
            type="button"
            onClick={handleOpenComposeNew}
            className="flex flex-1 cursor-pointer items-center justify-center gap-2 rounded-lg bg-blue-600 px-3 py-2 text-sm font-medium text-white shadow-xs transition hover:bg-blue-700 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-blue-600"
          >
            <PenSquare className="h-4 w-4" />
            <span>写邮件</span>
          </button>
          <button
            type="button"
            onClick={() => setAddOpen(true)}
            aria-label="添加邮箱账号"
            title="添加邮箱账号"
            className="flex h-9 w-9 shrink-0 cursor-pointer items-center justify-center rounded-lg border border-slate-200 bg-white text-slate-600 shadow-xs transition hover:border-blue-300 hover:bg-blue-50 hover:text-blue-600 focus-visible:outline-2 focus-visible:outline-blue-600"
          >
            <Plus className="h-4 w-4" />
          </button>
        </div>

        <nav className="flex-1 space-y-4 overflow-y-auto px-2 pb-4 text-sm">
          <div className="space-y-0.5">
            <button
              type="button"
              onClick={() => {
                setSearchQuery("");
                setView({ scope: "all_inboxes", title: "所有收件箱" });
              }}
              className={`flex w-full cursor-pointer items-center justify-between rounded-lg px-3 py-2 transition ${
                view.scope === "all_inboxes" && !searchQuery
                  ? "bg-blue-50 font-semibold text-blue-700"
                  : "text-slate-700 hover:bg-slate-200/60"
              }`}
            >
              <span className="flex items-center gap-2.5">
                <Inbox className="h-4 w-4" />
                所有收件箱
              </span>
              {totalInboxUnread > 0 && (
                <span className="rounded-full bg-blue-600 px-1.5 py-0.5 text-[11px] font-medium text-white">
                  {totalInboxUnread}
                </span>
              )}
            </button>

            <button
              type="button"
              onClick={() => {
                setSearchQuery("");
                setView({ scope: "flagged", title: "星标邮件" });
              }}
              className={`flex w-full cursor-pointer items-center gap-2.5 rounded-lg px-3 py-2 transition ${
                view.scope === "flagged" && !searchQuery
                  ? "bg-blue-50 font-semibold text-blue-700"
                  : "text-slate-700 hover:bg-slate-200/60"
              }`}
            >
              <Star className="h-4 w-4" />
              星标邮件
            </button>

            <button
              type="button"
              onClick={() => {
                setSearchQuery("");
                setView({ scope: "drafts", title: "本地草稿" });
              }}
              className={`flex w-full cursor-pointer items-center justify-between rounded-lg px-3 py-2 transition ${
                view.scope === "drafts" && !searchQuery
                  ? "bg-blue-50 font-semibold text-blue-700"
                  : "text-slate-700 hover:bg-slate-200/60"
              }`}
            >
              <span className="flex items-center gap-2.5">
                <FileText className="h-4 w-4" />
                本地草稿
              </span>
              {drafts.length > 0 && (
                <span className="rounded-full bg-slate-200 px-1.5 py-0.5 text-[11px] font-medium text-slate-700">
                  {drafts.length}
                </span>
              )}
            </button>

            <button
              type="button"
              onClick={() => {
                setSearchQuery("");
                setView({ scope: "attachments", title: "全部附件" });
              }}
              className={`flex w-full cursor-pointer items-center gap-2.5 rounded-lg px-3 py-2 transition ${
                view.scope === "attachments" && !searchQuery
                  ? "bg-blue-50 font-semibold text-blue-700"
                  : "text-slate-700 hover:bg-slate-200/60"
              }`}
            >
              <Paperclip className="h-4 w-4" />
              全部附件
            </button>
          </div>

          {accounts.map((acc) => {
            const accFolders = foldersByAccount.get(acc.id) ?? [];
            const isCollapsed = Boolean(collapsedAccounts[acc.id]);
            const isEditing = editingAccountId === acc.id;
            const isDraggingThis = draggingAccountId === acc.id;
            const showLineBefore =
              dragDropTarget?.accountId === acc.id &&
              dragDropTarget.position === "before" &&
              !isDraggingThis;
            const showLineAfter =
              dragDropTarget?.accountId === acc.id &&
              dragDropTarget.position === "after" &&
              !isDraggingThis;
            const accUnread = accFolders
              .filter((f) => f.role === "inbox")
              .reduce((sum, f) => sum + f.unreadCount, 0);
            return (
              <div
                key={acc.id}
                ref={(el) => {
                  accountRowRefs.current[acc.id] = el;
                }}
                className={`relative space-y-0.5 rounded-lg transition ${
                  isDraggingThis
                    ? "border border-dashed border-slate-300 bg-slate-100/80 opacity-40"
                    : ""
                }`}
              >
                {showLineBefore && (
                  <div className="pointer-events-none absolute -top-0.5 right-1 left-1 z-20 flex items-center">
                    <span className="h-2 w-2 rounded-full bg-blue-600" />
                    <span className="h-0.5 flex-1 bg-blue-600" />
                  </div>
                )}
                {showLineAfter && (
                  <div className="pointer-events-none absolute right-1 -bottom-0.5 left-1 z-20 flex items-center">
                    <span className="h-2 w-2 rounded-full bg-blue-600" />
                    <span className="h-0.5 flex-1 bg-blue-600" />
                  </div>
                )}
                <div
                  onPointerDown={(e) => handleAccountPointerDown(e, acc.id)}
                  className="group flex items-center justify-between rounded-lg px-1.5 py-1 hover:bg-slate-200/50"
                >
                  <div className="flex min-w-0 flex-1 items-center gap-1">
                    <span
                      title="按住上下拖动排序"
                      className="cursor-grab text-slate-400 opacity-60 transition group-hover:opacity-100 active:cursor-grabbing"
                    >
                      <GripVertical className="h-3.5 w-3.5 shrink-0" />
                    </span>

                    <button
                      type="button"
                      onClick={() => toggleAccountCollapse(acc.id)}
                      aria-expanded={!isCollapsed}
                      aria-label={isCollapsed ? "展开文件夹" : "折叠文件夹"}
                      className="cursor-pointer rounded p-0.5 text-slate-400 hover:text-slate-700"
                    >
                      {isCollapsed ? (
                        <ChevronRight className="h-3.5 w-3.5 shrink-0" />
                      ) : (
                        <ChevronDown className="h-3.5 w-3.5 shrink-0" />
                      )}
                    </button>

                    {isEditing ? (
                      <input
                        type="text"
                        autoFocus
                        value={editingName}
                        onChange={(e) => setEditingName(e.target.value)}
                        onBlur={() => void handleCommitRename(acc)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") {
                            e.preventDefault();
                            void handleCommitRename(acc);
                          } else if (e.key === "Escape") {
                            setEditingAccountId(null);
                          }
                        }}
                        className="min-w-0 flex-1 rounded border border-blue-500 bg-white px-1.5 py-0.5 text-xs font-medium text-slate-900 outline-none"
                      />
                    ) : (
                      <button
                        type="button"
                        onClick={() => toggleAccountCollapse(acc.id)}
                        onDoubleClick={(e) => {
                          e.stopPropagation();
                          handleStartRename(acc);
                        }}
                        className="min-w-0 flex-1 cursor-pointer truncate text-left text-xs font-semibold text-slate-600"
                        title={`${acc.email}（单击折叠/展开，双击重命名，拖动可排序）`}
                      >
                        {acc.displayName}
                      </button>
                    )}
                  </div>

                  {!isEditing && (
                    <div className="flex shrink-0 items-center gap-0.5">
                      {isCollapsed && accUnread > 0 && (
                        <span className="mr-0.5 rounded-full bg-blue-100 px-1.5 py-0.5 text-[10px] font-semibold text-blue-700">
                          {accUnread}
                        </span>
                      )}
                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation();
                          setEditingConfigAccount(acc);
                          setAddOpen(true);
                        }}
                        aria-label={`编辑账号配置 ${acc.email}`}
                        title="编辑服务器与授权码"
                        className="cursor-pointer rounded p-0.5 text-slate-400 opacity-0 transition hover:bg-blue-50 hover:text-blue-600 group-hover:opacity-100 focus-visible:opacity-100"
                      >
                        <SlidersHorizontal className="h-3 w-3" />
                      </button>
                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation();
                          handleStartRename(acc);
                        }}
                        aria-label={`重命名账号 ${acc.email}`}
                        title="自定义显示名称"
                        className="cursor-pointer rounded p-0.5 text-slate-400 opacity-0 transition hover:bg-blue-50 hover:text-blue-600 group-hover:opacity-100 focus-visible:opacity-100"
                      >
                        <Pencil className="h-3 w-3" />
                      </button>
                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation();
                          void handleDeleteAccount(acc);
                        }}
                        aria-label={`移除账号 ${acc.email}`}
                        title="移除该账号"
                        className="cursor-pointer rounded p-0.5 text-slate-400 opacity-0 transition hover:bg-rose-50 hover:text-rose-600 group-hover:opacity-100 focus-visible:opacity-100"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  )}
                </div>

                {!isCollapsed &&
                  accFolders.map((folder) => {
                    const active =
                      view.scope === "folder" &&
                      view.folderId === folder.id &&
                      !searchQuery;
                    return (
                      <button
                        key={folder.id}
                        type="button"
                        onClick={() => {
                          setSearchQuery("");
                          setView({
                            scope: "folder",
                            accountId: acc.id,
                            folderId: folder.id,
                            title: `${acc.displayName} · ${folder.name}`,
                          });
                        }}
                        className={`flex w-full cursor-pointer items-center justify-between rounded-lg py-1.5 pr-3 pl-6 text-[13px] transition ${
                          active
                            ? "bg-blue-50 font-semibold text-blue-700"
                            : "text-slate-700 hover:bg-slate-200/60"
                        }`}
                      >
                        <span className="flex min-w-0 items-center gap-2">
                          {renderFolderIcon(folder.role)}
                          <span className="truncate">{folder.name}</span>
                        </span>
                        {folder.unreadCount > 0 && (
                          <span className="ml-2 text-xs font-medium text-blue-600">
                            {folder.unreadCount}
                          </span>
                        )}
                      </button>
                    );
                  })}
              </div>
            );
          })}
        </nav>

        <div className="flex items-center justify-between border-t border-slate-200/80 px-3 py-2 text-xs text-slate-500">
          <span className="truncate">
            {accounts.length > 0
              ? `已接入 ${accounts.length} 个邮箱 · 实时推送`
              : "点击右上角 + 添加邮箱"}
          </span>
          <button
            type="button"
            onClick={() => setSettingsOpen(true)}
            aria-label="网络代理与 OAuth2 设置"
            title="网络代理与 OAuth2 设置"
            className="shrink-0 cursor-pointer rounded p-1 text-slate-500 transition hover:bg-slate-200/70 hover:text-blue-600"
          >
            <Settings className="h-3.5 w-3.5" />
          </button>
        </div>
      </aside>

      {/* 左侧栏与邮件列表之间的可拖动分隔竖线 */}
      <div
        role="separator"
        aria-orientation="vertical"
        aria-label="拖动调整左侧栏宽度（双击恢复默认）"
        title="左右拖动调整宽度，双击恢复默认"
        onPointerDown={(e) => handleStartResize("sidebar", e)}
        onDoubleClick={() => {
          setSidebarWidth(SIDEBAR_DEFAULT_WIDTH);
          persistLayoutWidths(SIDEBAR_DEFAULT_WIDTH, listWidthRef.current);
        }}
        className="group relative z-10 -mx-0.5 flex w-1.5 shrink-0 cursor-col-resize items-stretch justify-center select-none"
      >
        <div
          className={`transition-colors ${
            resizingPane === "sidebar"
              ? "w-0.5 bg-blue-500"
              : "w-px bg-slate-200 group-hover:w-0.5 group-hover:bg-blue-400"
          }`}
        />
      </div>

      {/* 中间栏：搜索栏 + 邮件列表 / 附件中心 */}
      <section
        style={{ width: `${listWidth}px` }}
        className="flex shrink-0 flex-col bg-white"
      >
        <div className="space-y-2 border-b border-slate-200/80 px-3.5 py-3">
          <div className="flex items-center justify-between gap-2">
            <h2 className="truncate text-sm font-semibold text-slate-900">
              {searchQuery.trim()
                ? `搜索：${searchQuery.trim()}`
                : view.title}
            </h2>
            <div className="flex shrink-0 items-center gap-0.5">
              {view.scope !== "attachments" && view.scope !== "drafts" && (
                <>
                  <button
                    type="button"
                    onClick={() => void handleMarkAllSeen()}
                    disabled={batchBusy || accounts.length === 0}
                    aria-label="当前列表全部标为已读"
                    title="全部标为已读"
                    className="cursor-pointer rounded-md p-1.5 text-slate-500 transition hover:bg-slate-100 hover:text-blue-600 disabled:opacity-40"
                  >
                    <CheckCheck className="h-4 w-4" />
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setMultiSelectMode((v) => !v);
                      setSelectedIds(new Set());
                    }}
                    disabled={displayedMessages.length === 0}
                    aria-label="批量选择邮件"
                    title={multiSelectMode ? "退出多选" : "多选批量操作"}
                    className={`cursor-pointer rounded-md p-1.5 transition disabled:opacity-40 ${
                      multiSelectMode
                        ? "bg-blue-50 text-blue-600"
                        : "text-slate-500 hover:bg-slate-100 hover:text-blue-600"
                    }`}
                  >
                    <CheckSquare className="h-4 w-4" />
                  </button>
                </>
              )}
              <button
                type="button"
                onClick={() => void handleSync()}
                disabled={syncing || accounts.length === 0}
                aria-label="同步新邮件"
                title="增量同步新邮件"
                className="cursor-pointer rounded-md p-1.5 text-slate-600 transition hover:bg-slate-100 hover:text-blue-600 disabled:cursor-not-allowed disabled:opacity-40 focus-visible:outline-2 focus-visible:outline-blue-600"
              >
                {syncing ? (
                  <Loader2 className="h-4 w-4 animate-spin text-blue-600" />
                ) : (
                  <RefreshCw className="h-4 w-4" />
                )}
              </button>
            </div>
          </div>

          <div className="relative flex items-center">
            <Search className="pointer-events-none absolute left-2.5 h-3.5 w-3.5 text-slate-400" />
            <input
              ref={searchInputRef}
              type="text"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="搜索主题、发件人、摘要 (Ctrl+K)"
              aria-label="全文搜索邮件"
              className="w-full rounded-lg border border-slate-200 bg-slate-50 py-1.5 pr-7 pl-8 text-xs text-slate-800 outline-none transition focus:border-blue-500 focus:bg-white focus:ring-2 focus:ring-blue-100"
            />
            {searchQuery && (
              <button
                type="button"
                onClick={() => setSearchQuery("")}
                aria-label="清空搜索"
                className="absolute right-2 cursor-pointer text-slate-400 hover:text-slate-600"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            )}
          </div>

          {/* 快捷筛选条（全部 / 未读 / 带附件） */}
          {view.scope !== "attachments" && view.scope !== "drafts" && (
            <div className="flex items-center gap-1.5">
              {(
                [
                  { id: "all", label: "全部" },
                  { id: "unread", label: "仅未读" },
                  { id: "attachments", label: "带附件" },
                ] as const
              ).map((tab) => (
                <button
                  key={tab.id}
                  type="button"
                  onClick={() => setListFilter(tab.id)}
                  className={`cursor-pointer rounded-full px-2.5 py-0.5 text-[11px] font-medium transition ${
                    listFilter === tab.id
                      ? "bg-blue-600 text-white shadow-xs"
                      : "bg-slate-100 text-slate-600 hover:bg-slate-200/80"
                  }`}
                >
                  {tab.label}
                </button>
              ))}
            </div>
          )}

          {/* 多选批量操作条 */}
          {multiSelectMode &&
            view.scope !== "attachments" &&
            view.scope !== "drafts" && (
              <div className="flex items-center justify-between rounded-lg border border-blue-200 bg-blue-50/80 px-2.5 py-1.5 text-xs">
                <button
                  type="button"
                  onClick={() => {
                    if (selectedIds.size === displayedMessages.length) {
                      setSelectedIds(new Set());
                    } else {
                      setSelectedIds(
                        new Set(displayedMessages.map((m) => m.id))
                      );
                    }
                  }}
                  className="cursor-pointer font-medium text-blue-700 hover:underline"
                >
                  {selectedIds.size === displayedMessages.length
                    ? "取消全选"
                    : `全选 (${selectedIds.size}/${displayedMessages.length})`}
                </button>
                <div className="flex items-center gap-1">
                  <button
                    type="button"
                    disabled={batchBusy || selectedIds.size === 0}
                    onClick={() => void handleBatchSeen(true)}
                    title="批量标为已读"
                    className="inline-flex cursor-pointer items-center gap-1 rounded px-1.5 py-1 text-[11px] font-medium text-slate-700 hover:bg-white disabled:opacity-40"
                  >
                    <MailOpen className="h-3.5 w-3.5" />
                    已读
                  </button>
                  <button
                    type="button"
                    disabled={batchBusy || selectedIds.size === 0}
                    onClick={() => void handleBatchSeen(false)}
                    title="批量标为未读"
                    className="inline-flex cursor-pointer items-center gap-1 rounded px-1.5 py-1 text-[11px] font-medium text-slate-700 hover:bg-white disabled:opacity-40"
                  >
                    <Mail className="h-3.5 w-3.5" />
                    未读
                  </button>
                  <button
                    type="button"
                    disabled={batchBusy || selectedIds.size === 0}
                    onClick={() => void handleBatchDelete()}
                    title="批量删除选中邮件"
                    className="inline-flex cursor-pointer items-center gap-1 rounded px-1.5 py-1 text-[11px] font-medium text-rose-600 hover:bg-rose-50 disabled:opacity-40"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                    删除
                  </button>
                  {view.scope === "folder" && (
                    <select
                      aria-label="批量移动到文件夹"
                      disabled={batchBusy || selectedIds.size === 0}
                      value=""
                      onChange={(e) => {
                        const fid = Number(e.target.value);
                        if (fid > 0) void handleBatchMove(fid);
                      }}
                      className="max-w-22 cursor-pointer rounded border border-blue-200 bg-white px-1 py-0.5 text-[11px] text-slate-700 outline-none disabled:opacity-40"
                    >
                      <option value="">移动到...</option>
                      {(foldersByAccount.get(view.accountId) ?? [])
                        .filter((f) => f.id !== view.folderId)
                        .map((f) => (
                          <option key={f.id} value={f.id}>
                            {f.name}
                          </option>
                        ))}
                    </select>
                  )}
                </div>
              </div>
            )}
        </div>

        {statusToast && (
          <div className="border-b border-blue-100 bg-blue-50 px-4 py-1.5 text-xs text-blue-800">
            {statusToast}
          </div>
        )}

        {view.scope === "drafts" && !searchQuery.trim() ? (
          drafts.length === 0 ? (
            <div className="flex flex-1 flex-col items-center justify-center px-6 text-center text-sm text-slate-400">
              <FileText className="mb-2 h-9 w-9 text-slate-300" />
              <p>暂无本地草稿</p>
              <p className="mt-1 text-xs">
                在写邮件弹窗中点击左下角「存草稿」即可暂存到这里
              </p>
            </div>
          ) : (
            <div className="flex-1 divide-y divide-slate-100 overflow-y-auto">
              {drafts.map((d) => (
                <div
                  key={d.id}
                  className="group flex items-start justify-between gap-2 px-4 py-3 transition hover:bg-slate-50"
                >
                  <button
                    type="button"
                    onClick={() => handleOpenDraft(d)}
                    className="min-w-0 flex-1 cursor-pointer text-left"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="truncate text-sm font-medium text-slate-900">
                        {d.subject.trim() || "(无主题草稿)"}
                      </span>
                      <span className="shrink-0 text-[11px] text-slate-400">
                        {formatShortDate(d.updatedAt)}
                      </span>
                    </div>
                    <div className="mt-0.5 truncate text-xs text-slate-500">
                      收件人：{d.toText.trim() || "未填写"}
                    </div>
                    <div className="mt-1 flex items-center gap-2 text-[11px] text-slate-400">
                      <span className="truncate">
                        {d.bodyPlain.trim().slice(0, 50) || "暂无正文内容"}
                      </span>
                      {d.attachments.length > 0 && (
                        <span className="inline-flex shrink-0 items-center gap-0.5 rounded bg-slate-100 px-1.5 py-0.5 text-[10px] text-slate-600">
                          <Paperclip className="h-2.5 w-2.5" />
                          {d.attachments.length}
                        </span>
                      )}
                    </div>
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleDeleteDraftItem(d.id)}
                    aria-label="删除草稿"
                    title="删除草稿"
                    className="cursor-pointer rounded p-1.5 text-slate-400 opacity-0 transition hover:bg-rose-50 hover:text-rose-600 group-hover:opacity-100 focus-visible:opacity-100"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              ))}
            </div>
          )
        ) : view.scope === "attachments" && !searchQuery.trim() ? (
          allAttachments.length === 0 ? (
            <div className="flex flex-1 flex-col items-center justify-center px-6 text-center text-sm text-slate-400">
              <Paperclip className="mb-2 h-9 w-9 text-slate-300" />
              <p>暂无已缓存附件</p>
              <p className="mt-1 text-xs">
                打开含附件的邮件后会自动归集到这里
              </p>
            </div>
          ) : (
            <div className="flex-1 divide-y divide-slate-100 overflow-y-auto">
              {allAttachments.map((att) => (
                <div
                  key={att.id}
                  className="px-4 py-3 transition hover:bg-slate-50"
                >
                  <div className="flex items-start justify-between gap-2">
                    <button
                      type="button"
                      onClick={() => void openAttachment(att.id, showToast)}
                      className="min-w-0 flex-1 cursor-pointer text-left"
                      title="点击使用系统默认程序打开"
                    >
                      <div className="truncate text-sm font-medium text-slate-900 hover:text-blue-600">
                        {att.filename}
                      </div>
                      <div className="mt-0.5 text-[11px] text-slate-400">
                        {formatSize(att.size)} · {formatShortDate(att.dateTs)}
                      </div>
                    </button>
                    <button
                      type="button"
                      onClick={() => void saveAttachmentAs(att, showToast)}
                      aria-label={`另存 ${att.filename}`}
                      title="另存为"
                      className="cursor-pointer rounded p-1.5 text-slate-400 hover:bg-blue-50 hover:text-blue-600"
                    >
                      <Download className="h-3.5 w-3.5" />
                    </button>
                  </div>
                  <button
                    type="button"
                    onClick={() => void loadMessageById(att.messageId, false)}
                    className="mt-1.5 block w-full cursor-pointer truncate text-left text-xs text-slate-500 hover:text-blue-600"
                  >
                    来自：{att.fromName} · {att.subject}
                  </button>
                </div>
              ))}
            </div>
          )
        ) : accounts.length === 0 ? (
          <div className="flex flex-1 flex-col items-center justify-center px-6 text-center">
            <Inbox className="mb-3 h-10 w-10 text-slate-300" />
            <p className="text-sm font-medium text-slate-700">
              还没有接入任何邮箱
            </p>
            <p className="mt-1 text-xs text-slate-500">
              支持 QQ、163、126、腾讯/阿里企业邮自动配置
            </p>
            <button
              type="button"
              onClick={() => setAddOpen(true)}
              className="mt-4 inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-blue-600 px-3.5 py-2 text-xs font-medium text-white transition hover:bg-blue-700"
            >
              <Plus className="h-4 w-4" />
              立即添加邮箱
            </button>
          </div>
        ) : searching ? (
          <div className="flex flex-1 items-center justify-center text-xs text-slate-400">
            <Loader2 className="mr-2 h-4 w-4 animate-spin text-blue-600" />
            正在检索本地索引...
          </div>
        ) : displayedMessages.length === 0 ? (
          <div className="flex flex-1 flex-col items-center justify-center px-6 text-center text-sm text-slate-400">
            <Inbox className="mb-2 h-9 w-9 text-slate-300" />
            <p>
              {searchQuery.trim()
                ? "未找到匹配的邮件"
                : listFilter !== "all"
                  ? "当前筛选条件下暂无邮件"
                  : "当前列表暂无邮件"}
            </p>
            {listFilter !== "all" ? (
              <button
                type="button"
                onClick={() => setListFilter("all")}
                className="mt-3 cursor-pointer text-xs font-medium text-blue-600 hover:text-blue-700"
              >
                查看全部邮件
              </button>
            ) : (
              !searchQuery.trim() && (
                <button
                  type="button"
                  onClick={() => void handleSync()}
                  disabled={syncing}
                  className="mt-3 cursor-pointer text-xs font-medium text-blue-600 hover:text-blue-700"
                >
                  点击立即同步
                </button>
              )
            )}
          </div>
        ) : (
          <div ref={listParentRef} className="flex-1 overflow-y-auto">
            <div
              style={{
                height: `${rowVirtualizer.getTotalSize()}px`,
                position: "relative",
                width: "100%",
              }}
            >
              {rowVirtualizer.getVirtualItems().map((vRow) => {
                const msg = displayedMessages[vRow.index];
                const isSelected = selectedId === msg.id;
                const isChecked = selectedIds.has(msg.id);
                return (
                  <div
                    key={msg.id}
                    style={{
                      position: "absolute",
                      top: 0,
                      left: 0,
                      width: "100%",
                      height: `${vRow.size}px`,
                      transform: `translateY(${vRow.start}px)`,
                    }}
                  >
                    <button
                      type="button"
                      onClick={() => {
                        if (multiSelectMode) {
                          toggleSelectMessageId(msg.id);
                        } else {
                          void loadMessageById(msg.id, true);
                        }
                      }}
                      onContextMenu={(e) => {
                        e.preventDefault();
                        setContextMenu({
                          x: Math.min(e.clientX, window.innerWidth - 170),
                          y: Math.min(e.clientY, window.innerHeight - 160),
                          msg,
                        });
                      }}
                      className={`flex h-full w-full cursor-pointer items-center gap-2.5 border-b border-slate-100 px-4 py-2.5 text-left transition ${
                        isChecked
                          ? "bg-blue-50"
                          : isSelected
                            ? "bg-blue-50/90"
                            : "bg-white hover:bg-slate-50"
                      }`}
                    >
                      {multiSelectMode && (
                        <span className="shrink-0 text-blue-600">
                          {isChecked ? (
                            <CheckSquare className="h-4 w-4" />
                          ) : (
                            <Square className="h-4 w-4 text-slate-300" />
                          )}
                        </span>
                      )}
                      <div className="flex min-w-0 flex-1 flex-col justify-center">
                        <div className="flex items-center justify-between gap-2">
                          <div className="flex min-w-0 items-center gap-1.5">
                            {!msg.isSeen && (
                              <span
                                className="h-2 w-2 shrink-0 rounded-full bg-blue-600"
                                aria-label="未读"
                              />
                            )}
                            <span
                              className={`truncate text-sm ${
                                msg.isSeen
                                  ? "font-medium text-slate-700"
                                  : "font-semibold text-slate-950"
                              }`}
                            >
                              {msg.fromName || msg.fromAddr}
                            </span>
                          </div>
                          <span className="shrink-0 text-[11px] text-slate-400">
                            {formatShortDate(msg.dateTs)}
                          </span>
                        </div>

                        <div className="mt-0.5 flex items-center justify-between gap-2">
                          <span
                            className={`truncate text-xs ${
                              msg.isSeen
                                ? "text-slate-600"
                                : "font-semibold text-slate-900"
                            }`}
                          >
                            {msg.subject}
                          </span>
                          <div className="flex shrink-0 items-center gap-1">
                            {msg.hasAttachments && (
                              <Paperclip className="h-3.5 w-3.5 text-slate-400" />
                            )}
                            {msg.isFlagged && (
                              <Star className="h-3.5 w-3.5 fill-amber-400 text-amber-500" />
                            )}
                          </div>
                        </div>

                        <div className="mt-1 flex items-center justify-between gap-2">
                          <span className="truncate text-[11px] text-slate-400">
                            {msg.snippet ||
                              (view.scope === "all_inboxes" ||
                              searchQuery.trim()
                                ? msg.accountEmail
                                : "点击加载正文")}
                          </span>
                          {(view.scope === "all_inboxes" ||
                            searchQuery.trim()) &&
                            msg.snippet && (
                              <span className="max-w-28 shrink-0 truncate rounded bg-slate-100 px-1.5 py-0.5 text-[10px] text-slate-500">
                                {msg.accountEmail}
                              </span>
                            )}
                        </div>
                      </div>
                    </button>
                  </div>
                );
              })}
            </div>
            {view.scope === "folder" && !searchQuery.trim() && (
              <div className="border-t border-slate-100 p-3 text-center">
                <button
                  type="button"
                  onClick={() => void handleLoadOlder()}
                  disabled={loadingOlder}
                  className="inline-flex cursor-pointer items-center gap-1.5 rounded-md border border-slate-200 bg-slate-50 px-3 py-1.5 text-xs font-medium text-slate-600 transition hover:bg-slate-100 disabled:opacity-50"
                >
                  {loadingOlder && (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  )}
                  {loadingOlder ? "正在拉取更早邮件..." : "加载更早的历史邮件"}
                </button>
              </div>
            )}
          </div>
        )}
      </section>

      {/* 邮件列表与阅读区之间的可拖动分隔竖线 */}
      <div
        role="separator"
        aria-orientation="vertical"
        aria-label="拖动调整邮件列表宽度（双击恢复默认）"
        title="左右拖动调整宽度，双击恢复默认"
        onPointerDown={(e) => handleStartResize("list", e)}
        onDoubleClick={() => {
          setListWidth(LIST_DEFAULT_WIDTH);
          persistLayoutWidths(sidebarWidthRef.current, LIST_DEFAULT_WIDTH);
        }}
        className="group relative z-10 -mx-0.5 flex w-1.5 shrink-0 cursor-col-resize items-stretch justify-center select-none"
      >
        <div
          className={`transition-colors ${
            resizingPane === "list"
              ? "w-0.5 bg-blue-500"
              : "w-px bg-slate-200 group-hover:w-0.5 group-hover:bg-blue-400"
          }`}
        />
      </div>

      {/* 拖动分隔线时覆在全屏（含阅读区 iframe）之上的透明事件捕获层 */}
      {resizingPane && (
        <div className="fixed inset-0 z-40 cursor-col-resize" />
      )}

      {/* 右侧安全阅读器 */}
      <MailReader
        detail={detail}
        selectedMessageId={selectedId}
        autoLoadRemoteImages={autoLoadRemoteImages}
        threadItems={threadItems}
        accountFolders={activeDetailAccountFolders}
        loading={detailLoading}
        error={detailError}
        onSelectThreadMessage={(id) => void loadMessageById(id, true)}
        onToggleSeen={(id, next) => void handleToggleSeen(id, next)}
        onToggleFlagged={(id, next) => void handleToggleFlagged(id, next)}
        onReply={handleReply}
        onForward={handleForward}
        onDelete={(id) => void handleDeleteMessage(id)}
        onMove={(id, fid) => void handleMoveMessage(id, fid)}
        onNotify={showToast}
      />
      </div>

      {/* 跟随鼠标的邮箱拖拽悬浮预览卡片 */}
      {draggingAccountId && dragGhostPos && (() => {
        const dragged = accounts.find((a) => a.id === draggingAccountId);
        if (!dragged) return null;
        return (
          <div
            style={{
              left: `${dragGhostPos.x}px`,
              top: `${dragGhostPos.y}px`,
              width: `${dragGhostPos.width}px`,
            }}
            className="pointer-events-none fixed z-50 flex items-center gap-2 rounded-lg border border-blue-400/70 bg-white/95 px-2.5 py-2 text-xs font-semibold text-slate-800 shadow-xl ring-2 ring-blue-500/20 backdrop-blur-xs"
          >
            <GripVertical className="h-3.5 w-3.5 shrink-0 text-blue-500" />
            <Mail className="h-3.5 w-3.5 shrink-0 text-blue-600" />
            <span className="truncate">{dragged.displayName}</span>
          </div>
        );
      })()}

      {/* 添加 / 编辑账号弹窗 */}
      <AddAccountModal
        open={addOpen}
        editingAccount={editingConfigAccount}
        onClose={() => {
          setAddOpen(false);
          setEditingConfigAccount(null);
        }}
        onOpenSettings={() => setSettingsOpen(true)}
        onAdded={async (acc) => {
          await refreshSidebar();
          await refreshMessages(view);
          showToast(`已接入账号 ${acc.email}（如收件箱暂未拉取完成可点击右上角刷新同步）`);
        }}
        onUpdated={async (acc) => {
          await refreshSidebar();
          showToast(`已保存账号 ${acc.email} 的最新配置并重启后台连接`);
        }}
      />

      {/* 邮件列表右键菜单 */}
      {contextMenu && (
        <div
          style={{ left: `${contextMenu.x}px`, top: `${contextMenu.y}px` }}
          className="fixed z-50 w-40 rounded-lg border border-slate-200 bg-white py-1 text-xs shadow-xl"
          role="menu"
        >
          <button
            type="button"
            onClick={() => {
              void handleToggleSeen(contextMenu.msg.id, !contextMenu.msg.isSeen);
              setContextMenu(null);
            }}
            className="flex w-full cursor-pointer items-center gap-2 px-3 py-1.5 text-left text-slate-700 hover:bg-slate-100"
          >
            <MailOpen className="h-3.5 w-3.5 text-slate-500" />
            {contextMenu.msg.isSeen ? "标为未读" : "标为已读"}
          </button>
          <button
            type="button"
            onClick={() => {
              void handleToggleFlagged(
                contextMenu.msg.id,
                !contextMenu.msg.isFlagged
              );
              setContextMenu(null);
            }}
            className="flex w-full cursor-pointer items-center gap-2 px-3 py-1.5 text-left text-slate-700 hover:bg-slate-100"
          >
            <Star className="h-3.5 w-3.5 text-amber-500" />
            {contextMenu.msg.isFlagged ? "取消星标" : "添加星标"}
          </button>
          <div className="my-1 border-t border-slate-100" />
          <button
            type="button"
            onClick={() => {
              void handleDeleteMessage(contextMenu.msg.id);
              setContextMenu(null);
            }}
            className="flex w-full cursor-pointer items-center gap-2 px-3 py-1.5 text-left text-rose-600 hover:bg-rose-50"
          >
            <Trash2 className="h-3.5 w-3.5" />
            删除邮件
          </button>
        </div>
      )}

      {/* 网络代理、OAuth2 与签名设置弹窗 */}
      <SettingsModal
        open={settingsOpen}
        accounts={accounts}
        autoLoadRemoteImages={autoLoadRemoteImages}
        onChangeAutoLoadRemoteImages={handleChangeAutoLoadRemoteImages}
        notifySoundEnabled={notifySoundEnabled}
        onChangeNotifySoundEnabled={handleChangeNotifySoundEnabled}
        mailSignature={mailSignature}
        onChangeMailSignature={handleChangeMailSignature}
        accountSignatures={accountSignatures}
        onChangeAccountSignatures={handleChangeAccountSignatures}
        onClose={() => setSettingsOpen(false)}
        onSaved={(msg) => showToast(msg)}
        onFoundUpdate={(u) => setAvailableUpdate(u)}
        onImported={() => {
          void refreshSidebar().then(() => {
            void syncAccount()
              .then(async () => {
                await refreshSidebar();
                if (!searchQuery.trim()) await refreshMessages(view);
              })
              .catch(() => {});
          });
        }}
      />

      {/* 写信 / 回复 / 转发弹窗 */}
      <ComposeModal
        open={composeOpen}
        accounts={accounts}
        draft={composeDraft}
        autoLoadRemoteImages={autoLoadRemoteImages}
        mailSignature={mailSignature}
        accountSignatures={accountSignatures}
        onClose={() => setComposeOpen(false)}
        onNotify={showToast}
        onDraftChanged={() => void refreshDrafts()}
        onSent={(msg, sentAccountId) => {
          showToast(msg);
          void refreshDrafts();
          const sentFolder = folders.find(
            (f) => f.accountId === sentAccountId && f.role === "sent"
          );
          const syncSentOnce = () =>
            void syncAccount(sentAccountId, sentFolder?.id)
              .then(async () => {
                await refreshSidebar();
                if (!searchQueryRef.current.trim()) {
                  await refreshMessagesRef.current(viewRef.current);
                }
              })
              .catch(() => {});
          // 发信后立即同步一次，并在 3.5 秒后补同步一次（兼容网易等邮局 SMTP 异步归档到“已发送”的 1~3 秒延迟）
          syncSentOnce();
          window.setTimeout(syncSentOnce, 3500);
        }}
      />
      {/* 发现新版本更新弹窗（写信时不强制弹出，避免打断） */}
      {!composeOpen && (
        <UpdateModal
          update={availableUpdate}
          onClose={() => setAvailableUpdate(null)}
        />
      )}
    </div>
  );
}
