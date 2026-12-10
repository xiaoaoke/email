import { useEffect, useMemo, useRef, useState } from "react";
import { save as saveFileDialog } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { formatDateTime, sanitizeMailHtml } from "../utils/mailHtml";
import {
  ChevronDown,
  ChevronRight,
  Download,
  Eye,
  EyeOff,
  FolderInput,
  Forward,
  Loader2,
  MailOpen,
  MessagesSquare,
  Paperclip,
  Reply,
  ReplyAll,
  ShieldAlert,
  Star,
  Trash2,
} from "lucide-react";
import {
  openAttachment,
  saveAttachmentAs,
  type AttachmentRecord,
  type Folder,
  type MessageDetail,
  type ThreadItem,
} from "../api/client";

interface MailReaderProps {
  detail: MessageDetail | null;
  selectedMessageId: number | null;
  autoLoadRemoteImages: boolean;
  threadItems: ThreadItem[];
  accountFolders: Folder[];
  loading: boolean;
  error: string | null;
  onSelectThreadMessage: (messageId: number) => void;
  onToggleSeen: (id: number, nextSeen: boolean) => void;
  onToggleFlagged: (id: number, nextFlagged: boolean) => void;
  onReply: (detail: MessageDetail, replyAll: boolean) => void;
  onForward: (detail: MessageDetail) => void;
  onDelete: (id: number) => void;
  onMove: (id: number, targetFolderId: number) => void;
  onNotify: (msg: string) => void;
}

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export default function MailReader({
  detail,
  selectedMessageId,
  autoLoadRemoteImages,
  threadItems,
  accountFolders,
  loading,
  error,
  onSelectThreadMessage,
  onToggleSeen,
  onToggleFlagged,
  onReply,
  onForward,
  onDelete,
  onMove,
  onNotify,
}: MailReaderProps) {
  const [allowRemoteMap, setAllowRemoteMap] = useState<Record<number, boolean>>(
    {}
  );
  const [moveOpen, setMoveOpen] = useState(false);
  const [threadExpanded, setThreadExpanded] = useState(true);
  const iframeRef = useRef<HTMLIFrameElement>(null);

  useEffect(() => {
    setMoveOpen(false);
  }, [detail?.id]);

  const handleIframeLoad = () => {
    const doc = iframeRef.current?.contentDocument;
    if (!doc) return;
    doc.querySelectorAll("a[href]").forEach((anchor) => {
      anchor.addEventListener("click", (e) => {
        const href = anchor.getAttribute("href")?.trim();
        if (!href) return;
        if (/^(https?:|mailto:)/i.test(href)) {
          e.preventDefault();
          void openUrl(href).catch((err) =>
            onNotify(`打开外部链接失败：${String(err)}`)
          );
        }
      });
    });
  };

  const effectiveAllowRemote =
    autoLoadRemoteImages || (detail ? Boolean(allowRemoteMap[detail.id]) : false);

  const isStaleDetail =
    detail !== null &&
    selectedMessageId !== null &&
    detail.id !== selectedMessageId;

  const rendered = useMemo(() => {
    if (!detail?.textHtml) return null;
    return sanitizeMailHtml(detail.textHtml, effectiveAllowRemote);
  }, [detail?.id, detail?.textHtml, effectiveAllowRemote]);

  const handleOpenAttachment = async (att: AttachmentRecord) => {
    try {
      await openAttachment(att.id);
    } catch (err) {
      onNotify(`打开附件失败：${String(err)}`);
    }
  };

  const handleSaveAttachment = async (att: AttachmentRecord) => {
    try {
      const dest = await saveFileDialog({ defaultPath: att.filename });
      if (!dest) return;
      await saveAttachmentAs(att.id, dest);
      onNotify(`附件已保存到：${dest}`);
    } catch (err) {
      onNotify(`保存附件失败：${String(err)}`);
    }
  };

  if (loading) {
    return (
      <div className="flex flex-1 flex-col items-center justify-center bg-white text-slate-500">
        <Loader2 className="mb-2 h-6 w-6 animate-spin text-blue-600" />
        <p className="text-sm">正在按需拉取并解析邮件正文...</p>
      </div>
    );
  }

  if (error) {
    return (
      <div className="flex flex-1 flex-col items-center justify-center bg-white px-8 text-center">
        <div className="max-w-md rounded-xl border border-rose-200 bg-rose-50 p-4 text-sm text-rose-700">
          加载邮件详情失败：{error}
        </div>
      </div>
    );
  }

  if (!detail || isStaleDetail) {
    return (
      <div className="flex flex-1 flex-col items-center justify-center bg-white text-slate-400">
        <MailOpen className="mb-3 h-11 w-11 text-slate-300" />
        <p className="text-sm font-medium text-slate-500">
          在左侧选择一封邮件开始阅读
        </p>
        <p className="mt-1 text-xs text-slate-400">
          正文将在沙箱隔离环境中安全渲染
        </p>
      </div>
    );
  }

  const movableFolders = accountFolders.filter((f) => f.id !== detail.folderId);

  return (
    <article className="flex flex-1 flex-col overflow-hidden bg-white">
      {/* 邮件头部与操作工具栏 */}
      <header className="shrink-0 border-b border-slate-200 px-6 py-4">
        <div className="flex items-start justify-between gap-4">
          <h1 className="text-lg font-semibold leading-snug text-slate-900">
            {detail.subject}
          </h1>
          <div className="flex shrink-0 items-center gap-1">
            <button
              type="button"
              onClick={() => onReply(detail, false)}
              aria-label="回复"
              title="回复"
              className="cursor-pointer rounded-md p-2 text-slate-600 transition hover:bg-slate-100 hover:text-blue-600 focus-visible:outline-2 focus-visible:outline-blue-600"
            >
              <Reply className="h-4 w-4" />
            </button>
            <button
              type="button"
              onClick={() => onReply(detail, true)}
              aria-label="全部回复"
              title="全部回复"
              className="cursor-pointer rounded-md p-2 text-slate-600 transition hover:bg-slate-100 hover:text-blue-600 focus-visible:outline-2 focus-visible:outline-blue-600"
            >
              <ReplyAll className="h-4 w-4" />
            </button>
            <button
              type="button"
              onClick={() => onForward(detail)}
              aria-label="转发"
              title="转发"
              className="cursor-pointer rounded-md p-2 text-slate-600 transition hover:bg-slate-100 hover:text-blue-600 focus-visible:outline-2 focus-visible:outline-blue-600"
            >
              <Forward className="h-4 w-4" />
            </button>

            <div className="mx-1 h-4 w-px bg-slate-200" />

            <button
              type="button"
              onClick={() => onToggleFlagged(detail.id, !detail.isFlagged)}
              aria-label={detail.isFlagged ? "取消星标" : "标记星标"}
              title={detail.isFlagged ? "取消星标" : "标记星标"}
              className="cursor-pointer rounded-md p-2 text-slate-500 transition hover:bg-slate-100 focus-visible:outline-2 focus-visible:outline-blue-600"
            >
              <Star
                className={`h-4 w-4 ${
                  detail.isFlagged
                    ? "fill-amber-400 text-amber-500"
                    : "text-slate-400"
                }`}
              />
            </button>
            <button
              type="button"
              onClick={() => onToggleSeen(detail.id, !detail.isSeen)}
              aria-label={detail.isSeen ? "标记为未读" : "标记为已读"}
              title={detail.isSeen ? "标记为未读" : "标记为已读"}
              className="cursor-pointer rounded-md p-2 text-slate-500 transition hover:bg-slate-100 focus-visible:outline-2 focus-visible:outline-blue-600"
            >
              {detail.isSeen ? (
                <EyeOff className="h-4 w-4" />
              ) : (
                <Eye className="h-4 w-4 text-blue-600" />
              )}
            </button>

            {movableFolders.length > 0 && (
              <div className="relative">
                <button
                  type="button"
                  onClick={() => setMoveOpen((v) => !v)}
                  aria-label="移动到文件夹"
                  title="移动到文件夹"
                  className="cursor-pointer rounded-md p-2 text-slate-500 transition hover:bg-slate-100 hover:text-slate-800 focus-visible:outline-2 focus-visible:outline-blue-600"
                >
                  <FolderInput className="h-4 w-4" />
                </button>
                {moveOpen && (
                  <div className="absolute right-0 z-20 mt-1 w-44 rounded-lg border border-slate-200 bg-white py-1 shadow-lg">
                    {movableFolders.map((f) => (
                      <button
                        key={f.id}
                        type="button"
                        onClick={() => {
                          setMoveOpen(false);
                          onMove(detail.id, f.id);
                        }}
                        className="block w-full cursor-pointer truncate px-3 py-1.5 text-left text-xs text-slate-700 hover:bg-slate-100"
                      >
                        移至「{f.name}」
                      </button>
                    ))}
                  </div>
                )}
              </div>
            )}

            <button
              type="button"
              onClick={() => {
                const currentFolder = accountFolders.find(
                  (f) => f.id === detail.folderId
                );
                if (currentFolder?.role === "trash") {
                  if (
                    !window.confirm(
                      "该邮件已在「已删除」文件夹中，彻底删除后将无法恢复，是否继续？"
                    )
                  ) {
                    return;
                  }
                }
                onDelete(detail.id);
              }}
              aria-label="删除邮件"
              title="删除邮件"
              className="cursor-pointer rounded-md p-2 text-slate-500 transition hover:bg-rose-50 hover:text-rose-600 focus-visible:outline-2 focus-visible:outline-rose-600"
            >
              <Trash2 className="h-4 w-4" />
            </button>
          </div>
        </div>

        <div className="mt-3 space-y-1 text-xs text-slate-600">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <span className="font-semibold text-slate-900">
                {detail.fromName}
              </span>
              {detail.fromAddr && (
                <span className="ml-1.5 text-slate-500">
                  &lt;{detail.fromAddr}&gt;
                </span>
              )}
            </div>
            <time className="text-slate-500">
              {formatDateTime(detail.dateTs)}
            </time>
          </div>
          {detail.to.length > 0 && (
            <div className="truncate">
              <span className="text-slate-400">收件人：</span>
              <span>{detail.to.join("，")}</span>
            </div>
          )}
          {detail.cc.length > 0 && (
            <div className="truncate">
              <span className="text-slate-400">抄送：</span>
              <span>{detail.cc.join("，")}</span>
            </div>
          )}
        </div>

        {rendered && rendered.blockedRemoteCount > 0 && !effectiveAllowRemote && (
          <div className="mt-3 flex items-center justify-between gap-3 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-xs text-amber-900">
            <div className="flex items-center gap-2">
              <ShieldAlert className="h-4 w-4 shrink-0 text-amber-600" />
              <span>
                已拦截 {rendered.blockedRemoteCount} 张远程图片以保护隐私。
              </span>
            </div>
            <button
              type="button"
              onClick={() =>
                setAllowRemoteMap((prev) => ({ ...prev, [detail.id]: true }))
              }
              className="shrink-0 cursor-pointer rounded-md bg-amber-600 px-2.5 py-1 font-medium text-white transition hover:bg-amber-700"
            >
              显示远程图片
            </button>
          </div>
        )}

        {/* 往来邮件会话聚合条 */}
        {threadItems.length > 1 && (
          <div className="mt-3 rounded-lg border border-slate-200 bg-slate-50/80">
            <button
              type="button"
              onClick={() => setThreadExpanded((v) => !v)}
              className="flex w-full cursor-pointer items-center justify-between px-3 py-2 text-xs font-medium text-slate-700 hover:text-slate-900"
            >
              <span className="flex items-center gap-1.5">
                <MessagesSquare className="h-3.5 w-3.5 text-blue-600" />
                往来会话（共 {threadItems.length} 封）
              </span>
              {threadExpanded ? (
                <ChevronDown className="h-3.5 w-3.5 text-slate-400" />
              ) : (
                <ChevronRight className="h-3.5 w-3.5 text-slate-400" />
              )}
            </button>
            {threadExpanded && (
              <div className="max-h-36 divide-y divide-slate-200/70 overflow-y-auto border-t border-slate-200/70">
                {threadItems.map((item) => {
                  const isCurrent = item.id === detail.id;
                  return (
                    <button
                      key={item.id}
                      type="button"
                      onClick={() => {
                        if (!isCurrent) onSelectThreadMessage(item.id);
                      }}
                      className={`flex w-full cursor-pointer items-center justify-between gap-3 px-3 py-1.5 text-left text-xs transition ${
                        isCurrent
                          ? "bg-blue-50 font-semibold text-blue-700"
                          : "text-slate-600 hover:bg-white"
                      }`}
                    >
                      <span className="min-w-0 truncate">
                        {item.fromName || item.fromAddr}
                        {item.snippet ? ` · ${item.snippet}` : ""}
                      </span>
                      <span className="shrink-0 text-[11px] text-slate-400">
                        {formatDateTime(item.dateTs)}
                      </span>
                    </button>
                  );
                })}
              </div>
            )}
          </div>
        )}

        {/* 可点击打开 / 另存为的附件条 */}
        {detail.attachments.length > 0 && (
          <div className="mt-3 flex flex-wrap gap-2">
            {detail.attachments.map((att) => (
              <div
                key={att.id}
                className="inline-flex items-center overflow-hidden rounded-md border border-slate-200 bg-slate-50 text-xs text-slate-700"
              >
                <button
                  type="button"
                  onClick={() => void handleOpenAttachment(att)}
                  title="点击使用系统默认程序打开"
                  className="inline-flex cursor-pointer items-center gap-1.5 px-2.5 py-1.5 transition hover:bg-slate-100"
                >
                  <Paperclip className="h-3.5 w-3.5 text-slate-500" />
                  <span className="max-w-44 truncate font-medium">
                    {att.filename}
                  </span>
                  <span className="text-slate-400">
                    ({formatSize(att.size)})
                  </span>
                </button>
                <button
                  type="button"
                  onClick={() => void handleSaveAttachment(att)}
                  aria-label={`另存附件 ${att.filename}`}
                  title="另存为"
                  className="cursor-pointer border-l border-slate-200 px-2 py-1.5 text-slate-500 transition hover:bg-blue-50 hover:text-blue-600"
                >
                  <Download className="h-3.5 w-3.5" />
                </button>
              </div>
            ))}
          </div>
        )}
      </header>

      {/* 安全正文区域 */}
      <div className="flex-1 overflow-hidden bg-white">
        {rendered ? (
          <iframe
            ref={iframeRef}
            key={`${detail.id}-${effectiveAllowRemote ? "remote" : "safe"}`}
            title={detail.subject}
            sandbox="allow-same-origin"
            srcDoc={rendered.html}
            onLoad={handleIframeLoad}
            className="h-full w-full border-0 bg-white"
          />
        ) : (
          <div className="h-full overflow-y-auto px-6 py-5">
            <pre className="whitespace-pre-wrap font-sans text-sm leading-relaxed text-slate-800">
              {detail.textPlain || "(此邮件无正文内容)"}
            </pre>
          </div>
        )}
      </div>
    </article>
  );
}
