import { useEffect, useMemo, useRef, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { formatDateTime, sanitizeMailHtml } from "../utils/mailHtml";
import {
  buildHtmlTranslationPlan,
  buildPlainTranslationPlan,
  isLikelyForeignMail,
} from "../utils/mailTranslate";
import {
  ChevronDown,
  ChevronRight,
  Download,
  Eye,
  EyeOff,
  FolderInput,
  Forward,
  Languages,
  Loader2,
  MailOpen,
  MessagesSquare,
  Paperclip,
  RefreshCw,
  Reply,
  ReplyAll,
  ShieldAlert,
  Star,
  Trash2,
} from "lucide-react";
import {
  openAttachment,
  saveAttachmentAs,
  translateMessageTexts,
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
  const [translating, setTranslating] = useState(false);
  const [translateMode, setTranslateMode] = useState<
    "original" | "translated" | "bilingual"
  >("original");
  const [translationState, setTranslationState] = useState<{
    messageId: number;
    subject: string | null;
    bodyTranslations: string[];
    fromCache: boolean;
    engineLabel: string;
  } | null>(null);
  const [translateError, setTranslateError] = useState<string | null>(null);
  const translateSeqRef = useRef(0);
  const iframeRef = useRef<HTMLIFrameElement>(null);

  useEffect(() => {
    setMoveOpen(false);
    translateSeqRef.current += 1;
    setTranslating(false);
    setTranslateMode("original");
    setTranslationState(null);
    setTranslateError(null);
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

  const htmlPlan = useMemo(() => {
    if (!rendered) return null;
    return buildHtmlTranslationPlan(rendered.html);
  }, [rendered]);

  const plainPlan = useMemo(() => {
    if (rendered || !detail?.textPlain) return null;
    return buildPlainTranslationPlan(detail.textPlain);
  }, [rendered, detail?.textPlain]);

  const likelyForeign = useMemo(() => {
    if (!detail) return false;
    return isLikelyForeignMail(detail.subject, detail.textPlain, detail.textHtml);
  }, [detail?.id, detail?.subject, detail?.textPlain, detail?.textHtml]);

  const activeTranslation =
    detail && translationState && translationState.messageId === detail.id
      ? translationState
      : null;

  const finalIframeHtml = useMemo(() => {
    if (!rendered) return null;
    if (!activeTranslation || translateMode === "original" || !htmlPlan) {
      return rendered.html;
    }
    return htmlPlan.render(activeTranslation.bodyTranslations, translateMode);
  }, [rendered, activeTranslation, translateMode, htmlPlan]);

  const finalPlainText = useMemo(() => {
    if (!detail) return "";
    if (!activeTranslation || translateMode === "original" || !plainPlan) {
      return detail.textPlain || "(此邮件无正文内容)";
    }
    return plainPlan.render(activeTranslation.bodyTranslations, translateMode);
  }, [detail, activeTranslation, translateMode, plainPlan]);

  const handleTranslate = async (forceRefresh = false) => {
    if (!detail || translating) return;
    if (!forceRefresh && activeTranslation) {
      setTranslateMode((prev) =>
        prev === "original" ? "translated" : "original"
      );
      return;
    }
    const bodyTexts = htmlPlan ? htmlPlan.texts : (plainPlan?.texts ?? []);
    const hasSubject = detail.subject.trim().length > 0;
    const payload = hasSubject ? [detail.subject, ...bodyTexts] : bodyTexts;
    if (payload.length === 0) {
      onNotify("当前邮件没有可翻译的文本内容");
      return;
    }

    const reqSeq = ++translateSeqRef.current;
    const targetMsgId = detail.id;
    setTranslating(true);
    setTranslateError(null);
    try {
      const res = await translateMessageTexts(targetMsgId, payload, forceRefresh);
      if (reqSeq !== translateSeqRef.current) return;
      const translatedSubject = hasSubject ? (res.translations[0] ?? null) : null;
      const bodyTranslations = hasSubject
        ? res.translations.slice(1)
        : res.translations;
      setTranslationState({
        messageId: targetMsgId,
        subject: translatedSubject,
        bodyTranslations,
        fromCache: res.fromCache,
        engineLabel: res.engineLabel,
      });
      setTranslateMode("translated");
    } catch (err) {
      if (reqSeq !== translateSeqRef.current) return;
      const msg = String(err);
      setTranslateError(msg);
      onNotify(`翻译失败：${msg}`);
    } finally {
      if (reqSeq === translateSeqRef.current) {
        setTranslating(false);
      }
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
          <div className="min-w-0 flex-1">
            <h1 className="text-lg font-semibold leading-snug text-slate-900">
              {activeTranslation &&
              translateMode !== "original" &&
              activeTranslation.subject
                ? activeTranslation.subject
                : detail.subject}
            </h1>
            {activeTranslation &&
              translateMode !== "original" &&
              activeTranslation.subject &&
              activeTranslation.subject !== detail.subject && (
                <p className="mt-0.5 text-xs text-slate-400">
                  原标题：{detail.subject}
                </p>
              )}
          </div>
          <div className="flex shrink-0 items-center gap-1">
            <button
              type="button"
              onClick={() => void handleTranslate(false)}
              disabled={translating}
              aria-label={
                activeTranslation && translateMode !== "original"
                  ? "切换为原文"
                  : "翻译邮件为中文"
              }
              title={
                activeTranslation && translateMode !== "original"
                  ? "切换为原文"
                  : "翻译邮件为中文"
              }
              className={`cursor-pointer rounded-md p-2 transition focus-visible:outline-2 focus-visible:outline-blue-600 disabled:opacity-50 ${
                activeTranslation && translateMode !== "original"
                  ? "bg-blue-50 text-blue-600"
                  : "text-slate-600 hover:bg-slate-100 hover:text-blue-600"
              }`}
            >
              {translating ? (
                <Loader2 className="h-4 w-4 animate-spin text-blue-600" />
              ) : (
                <Languages className="h-4 w-4" />
              )}
            </button>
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
              onClick={() => onDelete(detail.id)}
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

        {/* 外文检测提示条 / 翻译模式切换条 */}
        {(activeTranslation || likelyForeign || translateError) && (
          <div className="mt-3 flex flex-wrap items-center justify-between gap-2 rounded-lg border border-blue-100 bg-blue-50/70 px-3 py-2 text-xs text-blue-900">
            <div className="flex items-center gap-2">
              <Languages className="h-3.5 w-3.5 shrink-0 text-blue-600" />
              {translating ? (
                <span>正在翻译邮件内容，请稍候...</span>
              ) : activeTranslation ? (
                <span>
                  已由 <strong>{activeTranslation.engineLabel}</strong> 翻译为中文
                  {activeTranslation.fromCache ? "（本地缓存）" : ""}
                </span>
              ) : translateError ? (
                <span className="text-rose-700">翻译失败：{translateError}</span>
              ) : (
                <span>检测到外文邮件，可一键翻译为中文（保留原邮件排版）</span>
              )}
            </div>
            <div className="flex items-center gap-1.5">
              {activeTranslation ? (
                <>
                  <div className="inline-flex overflow-hidden rounded-md border border-blue-200 bg-white">
                    <button
                      type="button"
                      onClick={() => setTranslateMode("translated")}
                      className={`cursor-pointer px-2.5 py-1 text-[11px] font-medium transition ${
                        translateMode === "translated"
                          ? "bg-blue-600 text-white"
                          : "text-slate-600 hover:bg-slate-50"
                      }`}
                    >
                      中文译文
                    </button>
                    <button
                      type="button"
                      onClick={() => setTranslateMode("bilingual")}
                      className={`cursor-pointer border-l border-blue-200 px-2.5 py-1 text-[11px] font-medium transition ${
                        translateMode === "bilingual"
                          ? "bg-blue-600 text-white"
                          : "text-slate-600 hover:bg-slate-50"
                      }`}
                    >
                      双语对照
                    </button>
                    <button
                      type="button"
                      onClick={() => setTranslateMode("original")}
                      className={`cursor-pointer border-l border-blue-200 px-2.5 py-1 text-[11px] font-medium transition ${
                        translateMode === "original"
                          ? "bg-blue-600 text-white"
                          : "text-slate-600 hover:bg-slate-50"
                      }`}
                    >
                      查看原文
                    </button>
                  </div>
                  <button
                    type="button"
                    onClick={() => void handleTranslate(true)}
                    disabled={translating}
                    title="重新翻译（忽略本地缓存）"
                    className="inline-flex cursor-pointer items-center gap-1 rounded-md border border-blue-200 bg-white px-2 py-1 text-[11px] text-blue-700 transition hover:bg-blue-50 disabled:opacity-50"
                  >
                    <RefreshCw className="h-3 w-3" />
                    重译
                  </button>
                </>
              ) : (
                <button
                  type="button"
                  onClick={() => void handleTranslate(false)}
                  disabled={translating}
                  className="inline-flex cursor-pointer items-center gap-1 rounded-md bg-blue-600 px-2.5 py-1 text-[11px] font-medium text-white transition hover:bg-blue-700 disabled:opacity-50"
                >
                  {translating ? (
                    <Loader2 className="h-3 w-3 animate-spin" />
                  ) : (
                    <Languages className="h-3 w-3" />
                  )}
                  翻译为中文
                </button>
              )}
            </div>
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
                  onClick={() => void openAttachment(att.id, onNotify)}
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
                  onClick={() => void saveAttachmentAs(att, onNotify)}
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
        {finalIframeHtml ? (
          <iframe
            ref={iframeRef}
            key={`${detail.id}-${effectiveAllowRemote ? "remote" : "safe"}-${translateMode}-${activeTranslation ? "tr" : "orig"}`}
            title={detail.subject}
            sandbox="allow-same-origin"
            srcDoc={finalIframeHtml}
            onLoad={handleIframeLoad}
            className="h-full w-full border-0 bg-white"
          />
        ) : (
          <div className="h-full overflow-y-auto px-6 py-5">
            <pre className="whitespace-pre-wrap font-sans text-sm leading-relaxed text-slate-800">
              {finalPlainText}
            </pre>
          </div>
        )}
      </div>
    </article>
  );
}
