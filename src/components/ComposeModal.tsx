import { useEffect, useMemo, useRef, useState } from "react";
import DOMPurify from "dompurify";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import {
  Loader2,
  Paperclip,
  Save,
  Send,
  Trash2,
  X,
} from "lucide-react";
import {
  deleteDraft,
  listContacts,
  saveDraft,
  sendEmail,
  type Account,
  type ContactSuggestion,
  type LocalDraft,
} from "../api/client";
import { sanitizeMailHtml } from "../utils/mailHtml";
import RichTextEditor from "./RichTextEditor";

export interface QuotedMailMeta {
  label: string;
  from: string;
  date: string;
  subject: string;
}

export interface ComposeDraft {
  draftId?: string | null;
  mode: "new" | "reply" | "reply_all" | "forward";
  accountId?: string;
  to?: string;
  cc?: string;
  bcc?: string;
  subject?: string;
  initialText?: string;
  initialHtml?: string | null;
  initialAttachments?: string[];
  quotedHtml?: string | null;
  quotedPlain?: string | null;
  quotedMeta?: QuotedMailMeta | null;
  forwardAttachmentsHint?: string | null;
  inReplyTo?: string | null;
  references?: string | null;
}

interface ComposeModalProps {
  open: boolean;
  accounts: Account[];
  draft: ComposeDraft | null;
  autoLoadRemoteImages: boolean;
  mailSignature: string;
  accountSignatures?: Record<string, string>;
  onClose: () => void;
  onSent: (msg: string, accountId: string) => void;
  onDraftChanged?: () => void;
  onNotify: (msg: string) => void;
}

function AddressAutocompleteInput({
  id,
  value,
  onChange,
  placeholder,
}: {
  id: string;
  value: string;
  onChange: (next: string) => void;
  placeholder: string;
}) {
  const [focused, setFocused] = useState(false);
  const [items, setItems] = useState<ContactSuggestion[]>([]);
  const [activeIdx, setActiveIdx] = useState(0);

  const lastToken = useMemo(() => {
    const parts = value.split(/[,;，；]/);
    return (parts[parts.length - 1] ?? "").trim();
  }, [value]);

  useEffect(() => {
    if (!focused) {
      setItems([]);
      return;
    }
    const timer = setTimeout(() => {
      void listContacts(lastToken, 8)
        .then((res) => {
          setItems(res);
          setActiveIdx(0);
        })
        .catch(() => setItems([]));
    }, 120);
    return () => clearTimeout(timer);
  }, [lastToken, focused]);

  const applySuggestion = (c: ContactSuggestion) => {
    const idx = Math.max(
      value.lastIndexOf(","),
      value.lastIndexOf(";"),
      value.lastIndexOf("，"),
      value.lastIndexOf("；")
    );
    const prefix = idx >= 0 ? `${value.slice(0, idx + 1)} ` : "";
    onChange(`${prefix}${c.email}, `);
    setItems([]);
  };

  return (
    <div className="relative flex-1">
      <input
        id={id}
        type="text"
        value={value}
        onFocus={() => setFocused(true)}
        onBlur={() => setTimeout(() => setFocused(false), 150)}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (!focused || items.length === 0) return;
          if (e.key === "ArrowDown") {
            e.preventDefault();
            setActiveIdx((i) => (i + 1) % items.length);
          } else if (e.key === "ArrowUp") {
            e.preventDefault();
            setActiveIdx((i) => (i - 1 + items.length) % items.length);
          } else if (e.key === "Enter" || e.key === "Tab") {
            if (lastToken.length > 0 && items[activeIdx]) {
              e.preventDefault();
              applySuggestion(items[activeIdx]);
            }
          } else if (e.key === "Escape") {
            setItems([]);
          }
        }}
        placeholder={placeholder}
        className="w-full bg-transparent text-sm text-slate-900 outline-none"
      />
      {focused && items.length > 0 && (
        <div className="absolute top-full right-0 left-0 z-30 mt-1 max-h-48 overflow-y-auto rounded-lg border border-slate-200 bg-white py-1 shadow-lg">
          {items.map((c, idx) => (
            <button
              key={c.email}
              type="button"
              onMouseDown={(e) => {
                e.preventDefault();
                applySuggestion(c);
              }}
              className={`flex w-full cursor-pointer items-center justify-between px-3 py-1.5 text-left text-xs transition ${
                idx === activeIdx
                  ? "bg-blue-50 text-blue-800"
                  : "text-slate-700 hover:bg-slate-50"
              }`}
            >
              <span className="truncate font-medium">{c.name}</span>
              <span className="ml-2 shrink-0 text-[11px] text-slate-400">
                {c.email}
              </span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

function splitAddresses(raw: string): string[] {
  const result: string[] = [];
  let current = "";
  let inQuotes = false;
  let escaped = false;
  let angleDepth = 0;

  for (let i = 0; i < raw.length; i++) {
    const ch = raw[i];
    if (escaped) {
      current += ch;
      escaped = false;
      continue;
    }
    if (ch === "\\" && inQuotes) {
      current += ch;
      escaped = true;
      continue;
    }
    if (ch === '"') {
      inQuotes = !inQuotes;
      current += ch;
      continue;
    }
    if (!inQuotes) {
      if (ch === "<") {
        angleDepth += 1;
        current += ch;
        continue;
      }
      if (ch === ">" && angleDepth > 0) {
        angleDepth -= 1;
        current += ch;
        continue;
      }
      if (
        angleDepth === 0 &&
        (ch === "," || ch === ";" || ch === "，" || ch === "；" || ch === "\n")
      ) {
        const trimmed = current.trim();
        if (trimmed) result.push(trimmed);
        current = "";
        continue;
      }
    }
    current += ch;
  }
  const tail = current.trim();
  if (tail) result.push(tail);
  return result;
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
  autoLoadRemoteImages,
  mailSignature,
  accountSignatures,
  onClose,
  onSent,
  onDraftChanged,
  onNotify,
}: ComposeModalProps) {
  // 保存和发送捕获同一封草稿的会话。后打开的写信窗口拥有独立的对象。
  const draftSession = useRef<{ id: string | null; sent: boolean }>({ id: null, sent: false });
  const [accountId, setAccountId] = useState("");
  const [to, setTo] = useState("");
  const [cc, setCc] = useState("");
  const [bcc, setBcc] = useState("");
  const [showCc, setShowCc] = useState(false);
  const [showBcc, setShowBcc] = useState(false);
  const [subject, setSubject] = useState("");
  const [attachments, setAttachments] = useState<string[]>([]);
  const [includeQuote, setIncludeQuote] = useState(true);
  const [quoteHeight, setQuoteHeight] = useState(320);
  const [sending, setSending] = useState(false);
  const [savingDraft, setSavingDraft] = useState(false);
  const [draftNotice, setDraftNotice] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const editorRef = useRef<HTMLDivElement>(null);
  const quoteIframeRef = useRef<HTMLIFrameElement>(null);
  const accountsRef = useRef<Account[]>(accounts);
  accountsRef.current = accounts;
  const savedSnapshotRef = useRef("");
  const sessionSeqRef = useRef(0);
  const includeQuoteRef = useRef(includeQuote);
  includeQuoteRef.current = includeQuote;
  const accountIdRef = useRef(accountId);
  accountIdRef.current = accountId;
  const toRef = useRef(to);
  toRef.current = to;
  const ccRef = useRef(cc);
  ccRef.current = cc;
  const bccRef = useRef(bcc);
  bccRef.current = bcc;
  const subjectRef = useRef(subject);
  subjectRef.current = subject;
  const attachmentsRef = useRef(attachments);
  attachmentsRef.current = attachments;

  const resolveAccountSignature = (accId: string): string => {
    const perAccSig = accountSignatures?.[accId]?.trim();
    return perAccSig || mailSignature.trim();
  };

  const renderSignatureInnerHtml = (sig: string): string =>
    `<br />--<br />${escapeHtml(sig).replace(/\r?\n/g, "<br />")}`;

  const buildSnapshot = (
    curAccountId: string,
    curTo: string,
    curCc: string,
    curBcc: string,
    curSubject: string,
    curPlain: string,
    curHtml: string,
    curAtts: string[],
    withQuote: boolean
  ) =>
    JSON.stringify([
      curAccountId,
      curTo.trim(),
      curCc.trim(),
      curBcc.trim(),
      curSubject.trim(),
      curPlain.trim(),
      curHtml.trim(),
      curAtts,
      withQuote,
    ]);

  const handleRequestClose = () => {
    if (sending) return;
    if (savingDraft) {
      if (
        !window.confirm(
          "草稿正在保存中，现在关闭可能导致最新修改未保存，确定关闭吗？"
        )
      ) {
        return;
      }
      sessionSeqRef.current += 1;
      setSavingDraft(false);
      onClose();
      return;
    }
    const curPlain = editorRef.current?.innerText ?? "";
    const curHtml = editorRef.current?.innerHTML ?? "";
    const curSnap = buildSnapshot(
      accountId,
      to,
      cc,
      bcc,
      subject,
      curPlain,
      curHtml,
      attachments,
      includeQuote
    );
    const hasContent =
      Boolean(
        to.trim() ||
          cc.trim() ||
          bcc.trim() ||
          subject.trim() ||
          curPlain.trim() ||
          attachments.length > 0
      ) || curSnap !== savedSnapshotRef.current;
    if (hasContent && curSnap !== savedSnapshotRef.current) {
      if (
        !window.confirm(
          "当前邮件有尚未保存的修改，确定放弃并关闭吗？（如需保留请点「取消」后点击左下角「存草稿」）"
        )
      ) {
        return;
      }
    }
    sessionSeqRef.current += 1;
    setSavingDraft(false);
    onClose();
  };

  const handleChangeAccount = (nextAccountId: string) => {
    const prevSig = resolveAccountSignature(accountId);
    const nextSig = resolveAccountSignature(nextAccountId);
    setAccountId(nextAccountId);
    if (prevSig === nextSig || !editorRef.current) return;

    const el = editorRef.current;
    // 优先直接操作带标记的签名容器节点，完全保留正文中的加粗、颜色、图片、表格等富文本格式
    const sigEl = el.querySelector<HTMLElement>("[data-juyou-signature='true']");
    if (sigEl) {
      if (nextSig) {
        sigEl.innerHTML = renderSignatureInnerHtml(nextSig);
      } else {
        sigEl.remove();
      }
      return;
    }

    // 兼容历史纯文本草稿或无标记节点：若不含富文本子标签则做文本替换，否则仅追加签名节点不破坏原有富文本
    const hasRichTags = Boolean(
      el.querySelector("b, strong, i, em, u, font, span, img, table, ul, ol, a")
    );
    if (!hasRichTags) {
      const normalized = (el.innerText ?? "").replace(/\r\n/g, "\n");
      if (prevSig) {
        const markerWithBlank = `\n\n--\n${prevSig}`;
        const markerCompact = `--\n${prevSig}`;
        const trimmedEnd = normalized.trimEnd();
        if (trimmedEnd.endsWith(markerWithBlank)) {
          const bodyPart = trimmedEnd.slice(0, trimmedEnd.length - markerWithBlank.length);
          el.innerHTML = `${escapeHtml(bodyPart).replace(/\n/g, "<br />")}${
            nextSig
              ? `<div data-juyou-signature="true">${renderSignatureInnerHtml(nextSig)}</div>`
              : ""
          }`;
          return;
        }
        if (trimmedEnd.endsWith(markerCompact)) {
          const bodyPart = trimmedEnd
            .slice(0, trimmedEnd.length - markerCompact.length)
            .replace(/\n+$/, "");
          el.innerHTML = `${escapeHtml(bodyPart).replace(/\n/g, "<br />")}${
            nextSig
              ? `<div data-juyou-signature="true">${renderSignatureInnerHtml(nextSig)}</div>`
              : ""
          }`;
          return;
        }
      }
    }
    if (nextSig) {
      const wrapper = document.createElement("div");
      wrapper.setAttribute("data-juyou-signature", "true");
      wrapper.innerHTML = renderSignatureInnerHtml(nextSig);
      el.appendChild(wrapper);
    }
  };

  // 仅在打开弹窗或切换草稿时初始化表单，绝不因后台新邮件刷新 accounts 数组而清空正在编写的内容
  useEffect(() => {
    sessionSeqRef.current += 1;
    setSavingDraft(false);
    if (!open) return;
    const defaultAcc = draft?.accountId || accountsRef.current[0]?.id || "";
    draftSession.current = { id: draft?.draftId ?? null, sent: false };
    const hasQuote = Boolean(draft?.quotedHtml || draft?.quotedPlain);
    setAccountId(defaultAcc);
    setTo(draft?.to ?? "");
    setCc(draft?.cc ?? "");
    setBcc(draft?.bcc ?? "");
    setShowCc(Boolean(draft?.cc));
    setShowBcc(Boolean(draft?.bcc));
    setSubject(draft?.subject ?? "");
    setAttachments(draft?.initialAttachments ?? []);
    setIncludeQuote(hasQuote);
    setQuoteHeight(320);
    setDraftNotice(null);
    setErrorMsg(null);
    let initialPlainText = draft?.initialText ?? "";
    let initialHtmlText = "";
    if (editorRef.current) {
      if (draft?.initialHtml) {
        editorRef.current.innerHTML = DOMPurify.sanitize(draft.initialHtml, {
          USE_PROFILES: { html: true },
          ADD_ATTR: ["target", "style", "align", "color", "face", "size", "data-juyou-signature"],
          FORBID_TAGS: ["script", "iframe", "object", "embed", "form"],
        });
        initialPlainText = editorRef.current.innerText ?? "";
      } else {
        const baseText = draft?.initialText ?? "";
        const perAccSig = accountSignatures?.[defaultAcc]?.trim();
        const sig = perAccSig || mailSignature.trim();
        if (sig && !draft?.draftId) {
          const baseHtml = baseText
            ? `<div>${escapeHtml(baseText).replace(/\r?\n/g, "<br />")}</div>`
            : "<div><br /></div>";
          editorRef.current.innerHTML = `${baseHtml}<div data-juyou-signature="true">${renderSignatureInnerHtml(sig)}</div>`;
          initialPlainText = editorRef.current.innerText ?? "";
        } else {
          editorRef.current.innerText = baseText;
        }
      }
      initialHtmlText = editorRef.current.innerHTML ?? "";
      setTimeout(() => {
        const el = editorRef.current;
        if (!el) return;
        el.focus();
        const sel = window.getSelection();
        if (sel) {
          const range = document.createRange();
          range.setStart(el, 0);
          range.collapse(true);
          sel.removeAllRanges();
          sel.addRange(range);
        }
      }, 0);
    }
    savedSnapshotRef.current = buildSnapshot(
      defaultAcc,
      draft?.to ?? "",
      draft?.cc ?? "",
      draft?.bcc ?? "",
      draft?.subject ?? "",
      initialPlainText,
      initialHtmlText,
      draft?.initialAttachments ?? [],
      hasQuote
    );
  }, [open, draft, mailSignature, accountSignatures]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !sending) handleRequestClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  });

  // 保留原始邮件完整样式（含 <style> 与内嵌图片），远程图片加载遵循全局隐私设置
  const quotedRendered = useMemo(() => {
    if (!includeQuote || !draft?.quotedHtml) return null;
    return sanitizeMailHtml(draft.quotedHtml, autoLoadRemoteImages);
  }, [includeQuote, draft?.quotedHtml, autoLoadRemoteImages]);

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

  const removeSentDraft = async (id: string) => {
    try {
      await deleteDraft(id);
    } catch (err) {
      onNotify("邮件已发送，但草稿清理失败，请勿重复发送。" + String(err));
    }
    onDraftChanged?.();
  };

  const handleSaveDraft = async () => {
    if (sending || savingDraft) return;
    const session = draftSession.current;
    const reqSession = sessionSeqRef.current;
    const reqAccountId = accountId;
    const reqTo = to;
    const reqCc = cc;
    const reqBcc = bcc;
    const reqSubject = subject;
    const reqAttachments = [...attachments];
    const reqHtml = editorRef.current?.innerHTML ?? "";
    const reqPlain = editorRef.current?.innerText ?? "";
    const reqSnap = buildSnapshot(
      reqAccountId,
      reqTo,
      reqCc,
      reqBcc,
      reqSubject,
      reqPlain,
      reqHtml,
      reqAttachments,
      includeQuote
    );

    setErrorMsg(null);
    setDraftNotice(null);
    setSavingDraft(true);
    try {
      const saved: LocalDraft = await saveDraft({
        id: session.id,
        accountId: reqAccountId,
        mode: draft?.mode ?? "new",
        toText: reqTo,
        ccText: reqCc,
        bccText: reqBcc,
        subject: reqSubject,
        bodyHtml: reqHtml,
        bodyPlain: reqPlain,
        attachments: reqAttachments,
        quotedHtml: includeQuote ? (draft?.quotedHtml ?? null) : null,
        quotedPlain: includeQuote ? (draft?.quotedPlain ?? null) : null,
        quotedMetaJson:
          includeQuote && draft?.quotedMeta
            ? JSON.stringify(draft.quotedMeta)
            : null,
        inReplyTo: draft?.inReplyTo ?? null,
        referencesHeader: draft?.references ?? null,
      });
      // 若草稿保存期间邮件已经发出，立即清理迟到落库的残留草稿，防止再次误发
      if (session.sent) {
        await removeSentDraft(saved.id);
        return;
      }
      onDraftChanged?.();
      // 若保存期间已关闭窗口或切换至另一封草稿，严禁覆盖当前草稿 ID 与快照
      if (reqSession !== sessionSeqRef.current) {
        return;
      }
      session.id = saved.id;
      // 快照严格记录实际提交保存的内容，避免保存期间新增输入被误判为已保存
      savedSnapshotRef.current = reqSnap;
      const latestSnap = buildSnapshot(
        accountIdRef.current,
        toRef.current,
        ccRef.current,
        bccRef.current,
        subjectRef.current,
        editorRef.current?.innerText ?? "",
        editorRef.current?.innerHTML ?? "",
        attachmentsRef.current,
        includeQuoteRef.current
      );
      setDraftNotice(
        latestSnap === reqSnap
          ? "草稿已保存到本地草稿箱"
          : "草稿已保存（保存期间有新增修改，关闭前请再次点击存草稿）"
      );
    } catch (err) {
      if (reqSession === sessionSeqRef.current) {
        setErrorMsg(`保存草稿失败：${String(err)}`);
      }
    } finally {
      if (reqSession === sessionSeqRef.current) {
        setSavingDraft(false);
      }
    }
  };

  const handleSend = async (e: React.FormEvent) => {
    e.preventDefault();
    setErrorMsg(null);
    const toList = splitAddresses(to);
    const ccList = splitAddresses(cc);
    const bccList = splitAddresses(bcc);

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

    const session = draftSession.current;
    if (sending || session.sent) return;
    setSending(true);
    try {
      const msg = await sendEmail({
        accountId,
        to: toList,
        cc: ccList,
        bcc: bccList,
        subject: subject.trim() || "(无主题)",
        textPlain: finalPlain,
        textHtml: finalHtml,
        inReplyTo: draft?.inReplyTo ?? null,
        references: draft?.references ?? null,
        attachmentPaths: attachments,
      });
      session.sent = true;
      sessionSeqRef.current += 1;
      onSent(msg, accountId);
      if (session.id) await removeSentDraft(session.id);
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
            onClick={handleRequestClose}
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
              onChange={(e) => handleChangeAccount(e.target.value)}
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
            <AddressAutocompleteInput
              id="compose-to"
              value={to}
              onChange={setTo}
              placeholder="输入邮箱地址或联系人姓名，多个地址用逗号分隔"
            />
            <div className="flex items-center gap-2.5">
              {!showCc && (
                <button
                  type="button"
                  onClick={() => setShowCc(true)}
                  className="cursor-pointer text-xs font-medium text-blue-600 hover:text-blue-700"
                >
                  抄送
                </button>
              )}
              {!showBcc && (
                <button
                  type="button"
                  onClick={() => setShowBcc(true)}
                  className="cursor-pointer text-xs font-medium text-blue-600 hover:text-blue-700"
                >
                  密送
                </button>
              )}
            </div>
          </div>

          {showCc && (
            <div className="flex items-center gap-3 py-2.5">
              <label
                htmlFor="compose-cc"
                className="w-16 shrink-0 text-xs font-medium text-slate-500"
              >
                抄送
              </label>
              <AddressAutocompleteInput
                id="compose-cc"
                value={cc}
                onChange={setCc}
                placeholder="输入抄送邮箱或联系人姓名，多个地址用逗号分隔"
              />
            </div>
          )}

          {showBcc && (
            <div className="flex items-center gap-3 py-2.5">
              <label
                htmlFor="compose-bcc"
                className="w-16 shrink-0 text-xs font-medium text-slate-500"
              >
                密送
              </label>
              <AddressAutocompleteInput
                id="compose-bcc"
                value={bcc}
                onChange={setBcc}
                placeholder="输入密送邮箱或联系人姓名，收件人之间互不可见"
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

        {/* 固定富媒体工具栏 + 独立滚动的正文与引用区 */}
        <div className="flex min-h-0 flex-1 flex-col">
          {draft?.forwardAttachmentsHint && (
            <div className="shrink-0 border-b border-amber-200 bg-amber-50 px-5 py-2 text-xs text-amber-900">
              {draft.forwardAttachmentsHint}
            </div>
          )}
          <RichTextEditor
            editorRef={editorRef}
            placeholder={
              draft?.mode === "new"
                ? "在此输入邮件正文（支持直接粘贴截图、拖拽图片、插入表格与链接）..."
                : "在此输入回复内容（支持直接粘贴截图、拖拽图片、插入表格与链接）..."
            }
            onPickAttachments={() => void handlePickAttachments()}
            onNotifyError={(msg) => setErrorMsg(msg)}
          >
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
          </RichTextEditor>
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

        {draftNotice && !errorMsg && (
          <div className="border-t border-emerald-200 bg-emerald-50 px-5 py-1.5 text-xs text-emerald-700">
            {draftNotice}
          </div>
        )}

        {/* 底部操作栏 */}
        <div className="flex items-center justify-between border-t border-slate-200 bg-white px-5 py-3">
          <button
            type="button"
            onClick={() => void handleSaveDraft()}
            disabled={sending || savingDraft}
            className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-slate-200 bg-slate-50 px-3.5 py-2 text-xs font-medium text-slate-700 transition hover:bg-slate-100 disabled:opacity-60"
          >
            {savingDraft ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Save className="h-3.5 w-3.5" />
            )}
            存草稿
          </button>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={handleRequestClose}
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
        </div>
      </form>
    </div>
  );
}
