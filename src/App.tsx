import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { listen } from "@tauri-apps/api/event";
import { save as saveFileDialog } from "@tauri-apps/plugin-dialog";
import {
  ChevronDown,
  ChevronRight,
  Download,
  FileText,
  Folder as FolderIcon,
  GripVertical,
  Inbox,
  Loader2,
  Mail,
  Paperclip,
  Pencil,
  PenSquare,
  Plus,
  RefreshCw,
  Search,
  Send,
  Settings,
  ShieldAlert,
  Star,
  Trash2,
  X,
} from "lucide-react";
import {
  deleteAccount,
  deleteMessage,
  getMessageDetail,
  isTauriRuntime,
  listAccounts,
  listAllAttachments,
  listFolders,
  listMessages,
  listThreadMessages,
  loadOlderMessages,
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
  type MessageDetail,
  type MessageSummary,
  type ThreadItem,
} from "./api/client";
import AddAccountModal from "./components/AddAccountModal";
import ComposeModal, { type ComposeDraft } from "./components/ComposeModal";
import MailReader from "./components/MailReader";
import SettingsModal from "./components/SettingsModal";
import { formatDateTime } from "./utils/mailHtml";

type ViewTarget =
  | { scope: "all_inboxes"; title: string }
  | { scope: "flagged"; title: string }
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

export default function App() {
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [folders, setFolders] = useState<Folder[]>([]);
  const [messages, setMessages] = useState<MessageSummary[]>([]);
  const [allAttachments, setAllAttachments] = useState<AttachmentListItem[]>(
    []
  );
  const [view, setView] = useState<ViewTarget>({
    scope: "all_inboxes",
    title: "所有收件箱",
  });

  const [searchQuery, setSearchQuery] = useState("");
  const [searching, setSearching] = useState(false);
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

  const playNotifySound = useCallback(() => {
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
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [composeOpen, setComposeOpen] = useState(false);
  const [composeDraft, setComposeDraft] = useState<ComposeDraft | null>(null);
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

  const listParentRef = useRef<HTMLDivElement>(null);

  const rowVirtualizer = useVirtualizer({
    count: messages.length,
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

  const refreshSidebar = useCallback(async () => {
    if (!isTauriRuntime()) return;
    const [accs, flds] = await Promise.all([listAccounts(), listFolders()]);
    setAccounts(accs);
    setFolders(flds);
  }, []);

  const refreshMessages = useCallback(async (target: ViewTarget) => {
    if (!isTauriRuntime()) return;
    if (target.scope === "attachments") {
      const atts = await listAllAttachments(200);
      setAllAttachments(atts);
      return;
    }
    const list = await listMessages(
      target.scope === "folder"
        ? {
            scope: "folder",
            accountId: target.accountId,
            folderId: target.folderId,
            limit: 300,
          }
        : { scope: target.scope, limit: 300 }
    );
    setMessages(list);
  }, []);

  useEffect(() => {
    void refreshSidebar();
  }, [refreshSidebar]);

  useEffect(() => {
    if (searchQuery.trim()) return;
    void refreshMessages(view);
  }, [view, searchQuery, refreshMessages]);

  // Ctrl+K 快捷键聚焦全文搜索框
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        searchInputRef.current?.focus();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  // 防抖执行 FTS5 全文搜索
  useEffect(() => {
    const q = searchQuery.trim();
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
        .then((res) => setMessages(res))
        .catch((err) => showToast(`搜索失败：${String(err)}`))
        .finally(() => setSearching(false));
    }, 220);
    return () => clearTimeout(timer);
  }, [searchQuery, view, showToast]);

  // 监听 Rust 后台 IMAP IDLE 实时推送事件（新邮件秒级刷新 + 提示音 + 应用内弹窗）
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
      if (!searchQuery.trim()) void refreshMessages(view);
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
  }, [view, searchQuery, refreshSidebar, refreshMessages, playNotifySound, showToast]);

  // 兜底轻量轮询（每 60 秒）+ 窗口重新聚焦时静默检查，防止不支持 IDLE 的服务器漏信
  useEffect(() => {
    if (!isTauriRuntime() || accounts.length === 0) return;
    let lastFocusSync = Date.now();

    const silentSync = () => {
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
    };

    const timer = setInterval(silentSync, 60_000);
    const onFocus = () => {
      const now = Date.now();
      if (now - lastFocusSync > 15_000) {
        lastFocusSync = now;
        silentSync();
      }
    };
    window.addEventListener("focus", onFocus);
    return () => {
      clearInterval(timer);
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
      setSelectedId(messageId);
      setDetailError(null);
      setDetailLoading(true);
      try {
        const [d, thread] = await Promise.all([
          getMessageDetail(messageId),
          listThreadMessages(messageId),
        ]);
        setDetail(d);
        setThreadItems(thread);
        if (markReadInList) {
          setMessages((prev) =>
            prev.map((m) => (m.id === messageId ? { ...m, isSeen: true } : m))
          );
          void refreshSidebar();
          if (!searchQuery.trim()) void refreshMessages(view);
        }
      } catch (err) {
        setDetail(null);
        setThreadItems([]);
        setDetailError(String(err));
      } finally {
        setDetailLoading(false);
      }
    },
    [refreshSidebar, refreshMessages, view, searchQuery]
  );

  const handleToggleSeen = async (id: number, nextSeen: boolean) => {
    setMessages((prev) =>
      prev.map((m) => (m.id === id ? { ...m, isSeen: nextSeen } : m))
    );
    setDetail((prev) =>
      prev && prev.id === id ? { ...prev, isSeen: nextSeen } : prev
    );
    await setMessageSeen(id, nextSeen);
    void refreshSidebar();
  };

  const handleToggleFlagged = async (id: number, nextFlagged: boolean) => {
    setMessages((prev) =>
      prev.map((m) => (m.id === id ? { ...m, isFlagged: nextFlagged } : m))
    );
    setDetail((prev) =>
      prev && prev.id === id ? { ...prev, isFlagged: nextFlagged } : prev
    );
    await setMessageFlagged(id, nextFlagged);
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
    setLoadingOlder(true);
    try {
      const added = await loadOlderMessages(view.folderId, 50);
      await refreshSidebar();
      await refreshMessages(view);
      showToast(
        added > 0 ? `已向前加载 ${added} 封更早邮件` : "没有更早的历史邮件了"
      );
    } catch (err) {
      showToast(`加载历史邮件失败：${String(err)}`);
    } finally {
      setLoadingOlder(false);
    }
  };

  const handleReply = (d: MessageDetail, replyAll: boolean) => {
    const subj = d.subject.toLowerCase().startsWith("re:")
      ? d.subject
      : `Re: ${d.subject}`;
    const ownEmail =
      accounts.find((a) => a.id === d.accountId)?.email.toLowerCase() ?? "";
    const fromLower = d.fromAddr.toLowerCase();
    const ccList = replyAll
      ? Array.from(
          new Set(
            [...d.to, ...d.cc].filter((addr) => {
              const lower = addr.toLowerCase();
              return (
                (!fromLower || !lower.includes(fromLower)) &&
                (!ownEmail || !lower.includes(ownEmail))
              );
            })
          )
        ).join(", ")
      : "";
    setComposeDraft({
      mode: replyAll ? "reply_all" : "reply",
      accountId: d.accountId,
      to: d.fromAddr,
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
      references: d.messageId,
    });
    setComposeOpen(true);
  };

  const handleForward = (d: MessageDetail) => {
    const subj = d.subject.toLowerCase().startsWith("fwd:")
      ? d.subject
      : `Fwd: ${d.subject}`;
    setComposeDraft({
      mode: "forward",
      accountId: d.accountId,
      to: "",
      subject: subj,
      initialText: "",
      quotedHtml: d.textHtml,
      quotedPlain: extractQuoteBody(d),
      quotedMeta: {
        label: "转发邮件",
        from: `${d.fromName} <${d.fromAddr}>`,
        date: formatDateTime(d.dateTs),
        subject: d.subject,
      },
    });
    setComposeOpen(true);
  };

  const handleDeleteMessage = async (id: number) => {
    try {
      await deleteMessage(id);
      setMessages((prev) => prev.filter((m) => m.id !== id));
      if (selectedId === id) {
        setSelectedId(null);
        setDetail(null);
        setThreadItems([]);
      }
      await refreshSidebar();
      showToast("邮件已删除并同步到服务器");
    } catch (err) {
      showToast(`删除失败：${String(err)}`);
    }
  };

  const handleMoveMessage = async (id: number, targetFolderId: number) => {
    try {
      await moveMessage(id, targetFolderId);
      setMessages((prev) => prev.filter((m) => m.id !== id));
      if (selectedId === id) {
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

  const activeDetailAccountFolders = useMemo(() => {
    if (!detail) return [];
    return foldersByAccount.get(detail.accountId) ?? [];
  }, [detail, foldersByAccount]);

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-slate-50 text-slate-900">
      {/* 左侧栏 */}
      <aside className="flex w-60 shrink-0 flex-col border-r border-slate-200 bg-slate-50/80">
        <div className="flex items-center justify-between border-b border-slate-200/80 bg-white px-4 py-3">
          <div className="flex items-center gap-2 font-semibold text-slate-900">
            <img
              src="/logo.svg"
              alt="聚邮 HubMail"
              className="h-6 w-6 rounded-md object-contain"
            />
            <span>聚邮</span>
            <span className="text-[11px] font-medium text-slate-400">
              HubMail
            </span>
          </div>
          <button
            type="button"
            onClick={() => setAddOpen(true)}
            aria-label="添加邮箱账号"
            title="添加邮箱账号"
            className="cursor-pointer rounded-md p-1.5 text-slate-600 transition hover:bg-slate-100 hover:text-blue-600 focus-visible:outline-2 focus-visible:outline-blue-600"
          >
            <Plus className="h-4 w-4" />
          </button>
        </div>

        <div className="p-3">
          <button
            type="button"
            onClick={handleOpenComposeNew}
            className="flex w-full cursor-pointer items-center justify-center gap-2 rounded-lg bg-blue-600 px-3 py-2 text-sm font-medium text-white shadow-xs transition hover:bg-blue-700 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-blue-600"
          >
            <PenSquare className="h-4 w-4" />
            <span>写邮件</span>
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

      {/* 中间栏：搜索栏 + 邮件列表 / 附件中心 */}
      <section className="flex w-88 shrink-0 flex-col border-r border-slate-200 bg-white">
        <div className="space-y-2 border-b border-slate-200/80 px-3.5 py-3">
          <div className="flex items-center justify-between">
            <h2 className="truncate text-sm font-semibold text-slate-900">
              {searchQuery.trim()
                ? `搜索：${searchQuery.trim()}`
                : view.title}
            </h2>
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
        </div>

        {statusToast && (
          <div className="border-b border-blue-100 bg-blue-50 px-4 py-1.5 text-xs text-blue-800">
            {statusToast}
          </div>
        )}

        {view.scope === "attachments" && !searchQuery.trim() ? (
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
                      onClick={() => void openAttachment(att.id)}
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
                      onClick={async () => {
                        const dest = await saveFileDialog({
                          defaultPath: att.filename,
                        });
                        if (dest) {
                          await saveAttachmentAs(att.id, dest);
                          showToast(`已保存：${dest}`);
                        }
                      }}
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
        ) : messages.length === 0 ? (
          <div className="flex flex-1 flex-col items-center justify-center px-6 text-center text-sm text-slate-400">
            <Inbox className="mb-2 h-9 w-9 text-slate-300" />
            <p>{searchQuery.trim() ? "未找到匹配的邮件" : "当前列表暂无邮件"}</p>
            {!searchQuery.trim() && (
              <button
                type="button"
                onClick={() => void handleSync()}
                disabled={syncing}
                className="mt-3 cursor-pointer text-xs font-medium text-blue-600 hover:text-blue-700"
              >
                点击立即同步
              </button>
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
                const msg = messages[vRow.index];
                const isSelected = selectedId === msg.id;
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
                      onClick={() => void loadMessageById(msg.id, true)}
                      className={`flex h-full w-full cursor-pointer flex-col justify-center border-b border-slate-100 px-4 py-2.5 text-left transition ${
                        isSelected
                          ? "bg-blue-50/90"
                          : "bg-white hover:bg-slate-50"
                      }`}
                    >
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
                            (view.scope === "all_inboxes" || searchQuery.trim()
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

      {/* 右侧安全阅读器 */}
      <MailReader
        detail={detail}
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

      {/* 添加账号弹窗 */}
      <AddAccountModal
        open={addOpen}
        onClose={() => setAddOpen(false)}
        onOpenSettings={() => setSettingsOpen(true)}
        onAdded={async (acc) => {
          await refreshSidebar();
          await refreshMessages(view);
          showToast(`已成功接入账号 ${acc.email} 并完成收件箱首次同步`);
        }}
      />

      {/* 网络代理与 OAuth2 设置弹窗 */}
      <SettingsModal
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
        onSaved={(msg) => showToast(msg)}
      />

      {/* 写信 / 回复 / 转发弹窗 */}
      <ComposeModal
        open={composeOpen}
        accounts={accounts}
        draft={composeDraft}
        onClose={() => setComposeOpen(false)}
        onSent={(msg, sentAccountId) => {
          showToast(msg);
          void syncAccount(sentAccountId)
            .then(async () => {
              await refreshSidebar();
              if (!searchQuery.trim()) await refreshMessages(view);
            })
            .catch(() => {});
        }}
      />
    </div>
  );
}
