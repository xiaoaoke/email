import { useEffect, useMemo, useRef, useState } from "react";
import DOMPurify from "dompurify";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import {
  Loader2,
  Paperclip,
  Send,
  Trash2,
  X,
} from "lucide-react";
import { sendEmail, type Account } from "../api/client";
import { sanitizeMailHtml } from "../utils/mailHtml";
import RichTextEditor from "./RichTextEditor";

export interface QuotedMailMeta {
  label: string;
  from: string;
  date: string;
  subject: string;
}

export interface ComposeDraft {
  mode: "new" | "reply" | "reply_all" | "forward";
  accountId?: string;
  to?: string;
  cc?: string;
  subject?: string;
  initialText?: string;
  quotedHtml?: string | null;
  quotedPlain?: string | null;
  quotedMeta?: QuotedMailMeta | null;
  inReplyTo?: string | null;
  references?: string | null;
}

interface ComposeModalProps {
  open: boolean;
  accounts: Account[];
  draft: ComposeDraft | null;
  onClose: () => void;
  onSent: (msg: string, accountId: string) => void;
}

function splitAddresses(raw: string): string[] {
  return raw
    .split(/[,;，；\n]+/)
    .map((s) => s.trim())
    .filter(Boolean);
}

function fileBasename(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

export default function ComposeModal({
  open,
  accounts,
  draft,
  onClose,
  onSent,
}: ComposeModalProps) {
  const [accountId, setAccountId] = useState("");
  const [to, setTo] = useState("");
  const [cc, setCc] = useState("");
  const [showCc, setShowCc] = useState(false);
  const [subject, setSubject] = useState("");
  const [attachments, setAttachments] = useState<string[]>([]);
  const [includeQuote, setIncludeQuote] = useState(true);
  const [quoteHeight, setQuoteHeight] = useState(320);
  const [sending, setSending] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const editorRef = useRef<HTMLDivElement>(null);
  const quoteIframeRef = useRef<HTMLIFrameElement>(null);

  useEffect(() => {
    if (!open) return;
    const defaultAcc = draft?.accountId || accounts[0]?.id || "";
    setAccountId(defaultAcc);
    setTo(draft?.to ?? "");
    setCc(draft?.cc ?? "");
    setShowCc(Boolean(draft?.cc));
    setSubject(draft?.subject ?? "");
    setAttachments([]);
    setIncludeQuote(Boolean(draft?.quotedHtml || draft?.quotedPlain));
    setQuoteHeight(320);
    setErrorMsg(null);
    if (editorRef.current) {
      editorRef.current.innerText = draft?.initialText ?? "";
      setTimeout(() => {
        editorRef.current?.focus();
      }, 0);
    }
  }, [open, draft, accounts]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !sending) onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, sending, onClose]);

  // 保留原始邮件完整样式（含 <style> 与内嵌图片）供预览和发信拼接
  const quotedRendered = useMemo(() => {
    if (!includeQuote || !draft?.quotedHtml) return null;
    return sanitizeMailHtml(draft.quotedHtml, true);
  }, [includeQuote, draft?.quotedHtml]);

  if (!open) return null;

  const handlePickAttachments = async () => {
    try {
      const selected = await openFileDialog({ multiple: true });
      if (!selected) return;
      const list = Array.isArray(selected) ? selected : [selected];
      setAttachments((prev) => Array.from(new Set([...prev, ...list])));
    } catch (err) {
      setErrorMsg(`选择附件失败：${String(err)}`);
    }
  };

  const handleQuoteIframeLoad = () => {
    const doc = quoteIframeRef.current?.contentDocument;
    if (!doc) return;
    const h = Math.max(
      doc.documentElement.scrollHeight,
      doc.body?.scrollHeight ?? 0
    );
    if (h > 0) {
      setQuoteHeight(Math.min(Math.max(h + 16, 180), 900));
    }
  };

  const handleSend = async (e: React.FormEvent) => {
    e.preventDefault();
    setErrorMsg(null);
    const toList = splitAddresses(to);
    const ccList = splitAddresses(cc);

    if (!accountId) {
      setErrorMsg("请先添加并选择发件邮箱账号。");
      return;
    }
    if (toList.length === 0) {
      setErrorMsg("请填写至少一个收件人邮箱地址。");
      return;
    }

    const userPlain = editorRef.current?.innerText ?? "";
    const rawUserHtml = editorRef.current?.innerHTML ?? "";
    const cleanUserHtml = DOMPurify.sanitize(rawUserHtml, {
      USE_PROFILES: { html: true },
      ADD_ATTR: ["target", "style", "align", "color", "face", "size"],
      FORBID_TAGS: ["script", "iframe", "object", "embed", "form"],
    });

    const meta = draft?.quotedMeta;
    let finalPlain = userPlain;
    let finalHtml: string | null = cleanUserHtml || null;

    if (includeQuote && (quotedRendered || draft?.quotedPlain)) {
      const plainHeader = meta
        ? `\n\n--- ${meta.label} ---\n发件人: ${meta.from}\n时间: ${meta.date}\n主题: ${meta.subject}\n\n`
        : "\n\n--- 原始邮件 ---\n\n";
      finalPlain = `${userPlain}${plainHeader}${draft?.quotedPlain ?? ""}`;

      const htmlHeader = meta
        ? `<div style="margin:20px 0 12px;padding:10px 12px;border-left:3px solid #cbd5e1;background:#f8fafc;color:#475569;font-size:12px;line-height:1.6;">
            <div style="font-weight:600;color:#334155;">${escapeHtml(meta.label)}</div>
            <div>发件人：${escapeHtml(meta.from)}</div>
            <div>时间：${escapeHtml(meta.date)}</div>
            <div>主题：${escapeHtml(meta.subject)}</div>
          </div>`
        : `<hr style="margin:20px 0;border:none;border-top:1px solid #e2e8f0;" />`;

      if (quotedRendered) {
        finalHtml = `<div>${cleanUserHtml}</div>${htmlHeader}<div>${quotedRendered.preservedStyles}${quotedRendered.bodyInnerHtml}</div>`;
      } else if (draft?.quotedPlain) {
        finalHtml = `<div>${cleanUserHtml}</div>${htmlHeader}<blockquote style="margin:0;padding-left:12px;border-left:3px solid #cbd5e1;color:#475569;white-space:pre-wrap;">${escapeHtml(draft.quotedPlain)}</blockquote>`;
      }
    }

    setSending(true);
    try {
      const msg = await sendEmail({
        accountId,
        to: toList,
        cc: ccList,
        subject: subject.trim() || "(无主题)",
        textPlain: finalPlain,
        textHtml: finalHtml,
        inReplyTo: draft?.inReplyTo ?? null,
        references: draft?.references ?? null,
        attachmentPaths: attachments,
      });
      onSent(msg, accountId);
      onClose();
    } catch (err) {
      setErrorMsg(String(err));
    } finally {
      setSending(false);
    }
  };

  const modalTitle =
    draft?.mode === "reply"
      ? "回复邮件"
      : draft?.mode === "reply_all"
        ? "全部回复"
        : draft?.mode === "forward"
          ? "转发邮件"
          : "写新邮件";

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4 backdrop-blur-[1px]"
      role="dialog"
      aria-modal="true"
      aria-labelledby="compose-modal-title"
    >
      <form
        onSubmit={handleSend}
        onKeyDown={(e) => {
          if ((e.ctrlKey || e.metaKey) && e.key === "Enter" && !sending) {
            e.preventDefault();
            void handleSend(e);
          } else if (
            e.key === "Enter" &&
            (e.target as HTMLElement)?.tagName === "INPUT"
          ) {
            e.preventDefault();
          }
        }}
        className="flex h-[85vh] w-full max-w-4xl flex-col overflow-hidden rounded-xl border border-slate-200 bg-white shadow-2xl"
      >
        {/* 标题栏 */}
        <div className="flex items-center justify-between border-b border-slate-200 px-5 py-3.5">
          <h2
            id="compose-modal-title"
            className="text-base font-semibold text-slate-900"
          >
            {modalTitle}
          </h2>
          <button
            type="button"
            onClick={onClose}
            disabled={sending}
            aria-label="关闭写信窗口"
            className="cursor-pointer rounded-md p-1.5 text-slate-500 transition hover:bg-slate-100 hover:text-slate-800"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* 邮件头字段 */}
        <div className="divide-y divide-slate-100 border-b border-slate-200 px-5 text-sm">
          <div className="flex items-center gap-3 py-2.5">
            <label
              htmlFor="compose-from"
              className="w-16 shrink-0 text-xs font-medium text-slate-500"
            >
              发件人
            </label>
            <select
              id="compose-from"
              value={accountId}
              onChange={(e) => setAccountId(e.target.value)}
              className="flex-1 bg-transparent text-sm text-slate-900 outline-none"
            >
              {accounts.map((acc) => (
                <option key={acc.id} value={acc.id}>
                  {acc.displayName} &lt;{acc.email}&gt;
                </option>
              ))}
            </select>
          </div>

          <div className="flex items-center gap-3 py-2.5">
            <label
              htmlFor="compose-to"
              className="w-16 shrink-0 text-xs font-medium text-slate-500"
            >
              收件人
            </label>
            <input
              id="compose-to"
              type="text"
              value={to}
              onChange={(e) => setTo(e.target.value)}
              placeholder="输入邮箱地址，多个地址用逗号分隔"
              className="flex-1 bg-transparent text-sm text-slate-900 outline-none"
            />
            {!showCc && (
              <button
                type="button"
                onClick={() => setShowCc(true)}
                className="cursor-pointer text-xs font-medium text-blue-600 hover:text-blue-700"
              >
                抄送
              </button>
            )}
          </div>

          {showCc && (
            <div className="flex items-center gap-3 py-2.5">
              <label
                htmlFor="compose-cc"
                className="w-16 shrink-0 text-xs font-medium text-slate-500"
              >
                抄送
              </label>
              <input
                id="compose-cc"
                type="text"
                value={cc}
                onChange={(e) => setCc(e.target.value)}
                placeholder="输入抄送邮箱，多个地址用逗号分隔"
                className="flex-1 bg-transparent text-sm text-slate-900 outline-none"
              />
            </div>
          )}

          <div className="flex items-center gap-3 py-2.5">
            <label
              htmlFor="compose-subject"
              className="w-16 shrink-0 text-xs font-medium text-slate-500"
            >
              主题
            </label>
            <input
              id="compose-subject"
              type="text"
              value={subject}
              onChange={(e) => setSubject(e.target.value)}
              placeholder="请输入邮件主题"
              className="flex-1 bg-transparent text-sm font-medium text-slate-900 outline-none"
            />
          </div>
        </div>

        {/* 富媒体编辑器 + 保留原样式的引用区 */}
        <div className="flex-1 overflow-y-auto">
          <RichTextEditor
            editorRef={editorRef}
            placeholder={
              draft?.mode === "new"
                ? "在此输入邮件正文（支持直接粘贴截图、拖拽图片、插入表格与链接）..."
                : "在此输入回复内容（支持直接粘贴截图、拖拽图片、插入表格与链接）..."
            }
            onPickAttachments={() => void handlePickAttachments()}
            onNotifyError={(msg) => setErrorMsg(msg)}
          />

          {includeQuote && (quotedRendered || draft?.quotedPlain) && (
            <div className="mx-5 mb-5 overflow-hidden rounded-lg border border-slate-200 bg-slate-50/60">
              <div className="flex items-center justify-between border-b border-slate-200/80 bg-slate-50 px-3.5 py-2 text-xs text-slate-600">
                <div className="space-y-0.5">
                  <div className="font-semibold text-slate-700">
                    {draft?.quotedMeta?.label ?? "原始邮件"}
                  </div>
                  {draft?.quotedMeta && (
                    <div className="text-[11px] text-slate-500">
                      发件人：{draft.quotedMeta.from} · {draft.quotedMeta.date}
                    </div>
                  )}
                </div>
                <button
                  type="button"
                  onClick={() => setIncludeQuote(false)}
                  title="移除引用原文"
                  aria-label="移除引用原文"
                  className="cursor-pointer rounded p-1 text-slate-400 transition hover:bg-rose-50 hover:text-rose-600"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>

              {quotedRendered ? (
                <iframe
                  ref={quoteIframeRef}
                  title="原始邮件引用"
                  sandbox="allow-same-origin"
                  srcDoc={quotedRendered.html}
                  onLoad={handleQuoteIframeLoad}
                  style={{ height: `${quoteHeight}px` }}
                  className="w-full border-0 bg-white"
                />
              ) : (
                <pre className="whitespace-pre-wrap bg-white p-4 font-sans text-xs leading-relaxed text-slate-600">
                  {draft?.quotedPlain}
                </pre>
              )}
            </div>
          )}
        </div>

        {/* 已选附件列表 */}
        {attachments.length > 0 && (
          <div className="flex flex-wrap gap-2 border-t border-slate-100 bg-slate-50 px-5 py-2.5">
            {attachments.map((filePath) => (
              <span
                key={filePath}
                title={filePath}
                className="inline-flex items-center gap-1.5 rounded-md border border-slate-200 bg-white px-2.5 py-1 text-xs text-slate-700"
              >
                <Paperclip className="h-3 w-3 text-slate-400" />
                <span className="max-w-48 truncate">
                  {fileBasename(filePath)}
                </span>
                <button
                  type="button"
                  onClick={() =>
                    setAttachments((prev) => prev.filter((p) => p !== filePath))
                  }
                  aria-label={`移除附件 ${fileBasename(filePath)}`}
                  className="cursor-pointer text-slate-400 hover:text-rose-600"
                >
                  <X className="h-3 w-3" />
                </button>
              </span>
            ))}
          </div>
        )}

        {errorMsg && (
          <div
            role="alert"
            className="border-t border-rose-200 bg-rose-50 px-5 py-2 text-xs text-rose-700"
          >
            {errorMsg}
          </div>
        )}

        {/* 底部操作栏 */}
        <div className="flex items-center justify-end gap-2 border-t border-slate-200 bg-white px-5 py-3">
          <button
            type="button"
            onClick={onClose}
            disabled={sending}
            className="cursor-pointer rounded-lg px-4 py-2 text-sm font-medium text-slate-600 transition hover:bg-slate-100 disabled:opacity-60"
          >
            取消
          </button>
          <button
            type="submit"
            disabled={sending}
            className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-blue-600 px-5 py-2 text-sm font-medium text-white shadow-xs transition hover:bg-blue-700 disabled:cursor-not-allowed disabled:opacity-60"
          >
            {sending ? (
              <Loader2 className="h-4 w-4 animate-spin" />
            ) : (
              <Send className="h-4 w-4" />
            )}
            {sending ? "正在发送..." : "发送"}
          </button>
        </div>
      </form>
    </div>
  );
}
