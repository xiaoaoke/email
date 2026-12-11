import { useRef, useState } from "react";
import {
  AlignCenter,
  AlignLeft,
  AlignRight,
  Bold,
  Eraser,
  Highlighter,
  ImagePlus,
  Italic,
  Link2,
  List,
  ListOrdered,
  Minus,
  Palette,
  Paperclip,
  Quote,
  Redo2,
  Strikethrough,
  Table as TableIcon,
  Underline,
  Undo2,
} from "lucide-react";

interface RichTextEditorProps {
  editorRef: React.RefObject<HTMLDivElement | null>;
  placeholder: string;
  onPickAttachments: () => void;
  onNotifyError?: (msg: string) => void;
  children?: React.ReactNode;
}

const TEXT_COLORS = [
  "#0f172a",
  "#475569",
  "#dc2626",
  "#ea580c",
  "#d97706",
  "#16a34a",
  "#2563eb",
  "#7c3aed",
];

const BG_COLORS = [
  "transparent",
  "#fef08a",
  "#fed7aa",
  "#fecaca",
  "#bbf7d0",
  "#bfdbfe",
  "#e9d5ff",
  "#f1f5f9",
];

const FONT_FAMILIES = [
  { label: "默认字体", value: "" },
  { label: "微软雅黑", value: "Microsoft YaHei, sans-serif" },
  { label: "宋体", value: "SimSun, serif" },
  { label: "黑体", value: "SimHei, sans-serif" },
  { label: "等宽字体", value: "Consolas, monospace" },
];

const FONT_SIZES = [
  { label: "小 (12px)", value: "2" },
  { label: "常规 (14px)", value: "3" },
  { label: "偏大 (16px)", value: "4" },
  { label: "标题 (20px)", value: "5" },
  { label: "大标题 (24px)", value: "6" },
];

async function fileToOptimizedDataUrl(file: File): Promise<string> {
  const rawUrl = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(new Error("读取图片文件失败"));
    reader.readAsDataURL(file);
  });

  // GIF 保留动图原样；小于 400KB 的静态图直接返回
  if (file.type === "image/gif" || file.size <= 400 * 1024) {
    return rawUrl;
  }

  // 超大静态图片自动等比缩放至最大宽 1400px，避免邮件体积过大
  return new Promise<string>((resolve) => {
    const img = new Image();
    img.onload = () => {
      const maxWidth = 1400;
      if (img.width <= maxWidth) {
        resolve(rawUrl);
        return;
      }
      const scale = maxWidth / img.width;
      const canvas = document.createElement("canvas");
      canvas.width = maxWidth;
      canvas.height = Math.round(img.height * scale);
      const ctx = canvas.getContext("2d");
      if (!ctx) {
        resolve(rawUrl);
        return;
      }
      ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
      resolve(canvas.toDataURL("image/jpeg", 0.86));
    };
    img.onerror = () => resolve(rawUrl);
    img.src = rawUrl;
  });
}

export default function RichTextEditor({
  editorRef,
  placeholder,
  onPickAttachments,
  onNotifyError,
  children,
}: RichTextEditorProps) {
  const imageInputRef = useRef<HTMLInputElement>(null);
  const savedRangeRef = useRef<Range | null>(null);

  const [openPopover, setOpenPopover] = useState<
    null | "textColor" | "bgColor" | "link" | "table"
  >(null);
  const [linkUrl, setLinkUrl] = useState("https://");
  const [linkText, setLinkText] = useState("");
  const [tableRows, setTableRows] = useState(3);
  const [tableCols, setTableCols] = useState(3);
  const [isDraggingImage, setIsDraggingImage] = useState(false);

  const saveSelection = () => {
    const sel = window.getSelection();
    if (sel && sel.rangeCount > 0) {
      savedRangeRef.current = sel.getRangeAt(0).cloneRange();
    }
  };

  const restoreSelection = () => {
    const el = editorRef.current;
    if (!el) return;
    el.focus();
    const sel = window.getSelection();
    if (sel && savedRangeRef.current) {
      sel.removeAllRanges();
      sel.addRange(savedRangeRef.current);
    }
  };

  const exec = (cmd: string, value?: string) => {
    editorRef.current?.focus();
    document.execCommand(cmd, false, value);
    setOpenPopover(null);
  };

  const insertHtmlAtCursor = (html: string) => {
    restoreSelection();
    document.execCommand("insertHTML", false, html);
    setOpenPopover(null);
  };

  const handleInsertImages = async (files: FileList | File[]) => {
    const imageFiles = Array.from(files).filter((f) =>
      f.type.startsWith("image/")
    );
    if (imageFiles.length === 0) return;
    try {
      for (const file of imageFiles) {
        const dataUrl = await fileToOptimizedDataUrl(file);
        const safeAlt = file.name.replace(/"/g, "&quot;");
        insertHtmlAtCursor(
          `<img src="${dataUrl}" alt="${safeAlt}" style="max-width:min(100%,680px);height:auto;border-radius:6px;margin:10px 0;display:block;" /><br />`
        );
      }
    } catch (err) {
      onNotifyError?.(`插入图片失败：${String(err)}`);
    }
  };

  const handleInsertLink = () => {
    const url = linkUrl.trim();
    if (!url || !/^https?:\/\/|^mailto:/i.test(url)) {
      onNotifyError?.("请输入有效的 http://、https:// 或 mailto: 链接地址");
      return;
    }
    const label = (linkText.trim() || url)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;");
    const safeUrl = url.replace(/"/g, "&quot;");
    insertHtmlAtCursor(
      `<a href="${safeUrl}" target="_blank" rel="noopener noreferrer" style="color:#2563eb;text-decoration:underline;">${label}</a>&nbsp;`
    );
    setLinkUrl("https://");
    setLinkText("");
  };

  const handleInsertTable = () => {
    const r = Math.min(Math.max(Number(tableRows) || 3, 1), 12);
    const c = Math.min(Math.max(Number(tableCols) || 3, 1), 8);
    const headerCells = Array.from(
      { length: c },
      (_, idx) =>
        `<th style="border:1px solid #cbd5e1;padding:6px 10px;background:#f1f5f9;font-weight:600;text-align:left;">表头 ${idx + 1}</th>`
    ).join("");
    const bodyRows = Array.from({ length: Math.max(r - 1, 1) }, () => {
      const cells = Array.from(
        { length: c },
        () =>
          `<td style="border:1px solid #cbd5e1;padding:6px 10px;">&nbsp;</td>`
      ).join("");
      return `<tr>${cells}</tr>`;
    }).join("");
    const html = `<table style="border-collapse:collapse;width:100%;margin:10px 0;font-size:13px;"><thead><tr>${headerCells}</tr></thead><tbody>${bodyRows}</tbody></table><p><br /></p>`;
    insertHtmlAtCursor(html);
  };

  const handlePaste = (e: React.ClipboardEvent<HTMLDivElement>) => {
    const items = e.clipboardData?.items;
    if (!items) return;
    const pastedImages: File[] = [];
    for (let i = 0; i < items.length; i += 1) {
      if (items[i].type.startsWith("image/")) {
        const file = items[i].getAsFile();
        if (file) pastedImages.push(file);
      }
    }
    if (pastedImages.length > 0) {
      e.preventDefault();
      saveSelection();
      void handleInsertImages(pastedImages);
    }
  };

  const handleDrop = (e: React.DragEvent<HTMLDivElement>) => {
    setIsDraggingImage(false);
    const files = e.dataTransfer?.files;
    if (!files || files.length === 0) return;
    const hasImages = Array.from(files).some((f) =>
      f.type.startsWith("image/")
    );
    if (hasImages) {
      e.preventDefault();
      saveSelection();
      void handleInsertImages(files);
    }
  };

  const btnCls =
    "cursor-pointer rounded p-1.5 text-slate-600 transition hover:bg-slate-200/80 hover:text-slate-900 focus-visible:outline-2 focus-visible:outline-blue-600";

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {/* 隐藏的本地图片选择器 */}
      <input
        ref={imageInputRef}
        type="file"
        accept="image/*"
        multiple
        className="hidden"
        onChange={(e) => {
          if (e.target.files && e.target.files.length > 0) {
            void handleInsertImages(e.target.files);
            e.target.value = "";
          }
        }}
      />

      {/* 富媒体工具栏（固定在滚动区上方，绝不随正文或引用原文上滑） */}
      <div className="relative z-20 flex shrink-0 flex-wrap items-center gap-1 border-b border-slate-200 bg-slate-50 px-4 py-1.5">
        {/* 撤销 / 重做 */}
        <button
          type="button"
          onClick={() => exec("undo")}
          aria-label="撤销"
          title="撤销 (Ctrl+Z)"
          className={btnCls}
        >
          <Undo2 className="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          onClick={() => exec("redo")}
          aria-label="重做"
          title="重做 (Ctrl+Y)"
          className={btnCls}
        >
          <Redo2 className="h-3.5 w-3.5" />
        </button>

        <div className="mx-1 h-4 w-px bg-slate-300" />

        {/* 字体与字号 */}
        <select
          aria-label="字体"
          defaultValue=""
          onChange={(e) => {
            if (e.target.value) exec("fontName", e.target.value);
          }}
          className="cursor-pointer rounded border border-slate-200 bg-white px-1.5 py-1 text-xs text-slate-700 outline-none hover:border-slate-300 focus:border-blue-500"
        >
          {FONT_FAMILIES.map((f) => (
            <option key={f.label} value={f.value}>
              {f.label}
            </option>
          ))}
        </select>

        <select
          aria-label="字号"
          defaultValue="3"
          onChange={(e) => exec("fontSize", e.target.value)}
          className="cursor-pointer rounded border border-slate-200 bg-white px-1.5 py-1 text-xs text-slate-700 outline-none hover:border-slate-300 focus:border-blue-500"
        >
          {FONT_SIZES.map((s) => (
            <option key={s.value} value={s.value}>
              {s.label}
            </option>
          ))}
        </select>

        <div className="mx-1 h-4 w-px bg-slate-300" />

        {/* 文本格式 */}
        <button
          type="button"
          onClick={() => exec("bold")}
          aria-label="加粗"
          title="加粗 (Ctrl+B)"
          className={btnCls}
        >
          <Bold className="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          onClick={() => exec("italic")}
          aria-label="斜体"
          title="斜体 (Ctrl+I)"
          className={btnCls}
        >
          <Italic className="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          onClick={() => exec("underline")}
          aria-label="下划线"
          title="下划线 (Ctrl+U)"
          className={btnCls}
        >
          <Underline className="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          onClick={() => exec("strikeThrough")}
          aria-label="删除线"
          title="删除线"
          className={btnCls}
        >
          <Strikethrough className="h-3.5 w-3.5" />
        </button>

        {/* 文字颜色 */}
        <div className="relative">
          <button
            type="button"
            onClick={() => {
              saveSelection();
              setOpenPopover((v) => (v === "textColor" ? null : "textColor"));
            }}
            aria-label="文字颜色"
            title="文字颜色"
            className={btnCls}
          >
            <Palette className="h-3.5 w-3.5" />
          </button>
          {openPopover === "textColor" && (
            <div className="absolute left-0 z-30 mt-1.5 flex gap-1.5 rounded-lg border border-slate-200 bg-white p-2 shadow-lg">
              {TEXT_COLORS.map((color) => (
                <button
                  key={color}
                  type="button"
                  onClick={() => {
                    restoreSelection();
                    exec("foreColor", color);
                  }}
                  aria-label={`文字颜色 ${color}`}
                  style={{ backgroundColor: color }}
                  className="h-5 w-5 cursor-pointer rounded-full border border-slate-200 transition hover:scale-110"
                />
              ))}
            </div>
          )}
        </div>

        {/* 背景高亮 */}
        <div className="relative">
          <button
            type="button"
            onClick={() => {
              saveSelection();
              setOpenPopover((v) => (v === "bgColor" ? null : "bgColor"));
            }}
            aria-label="背景高亮"
            title="背景高亮"
            className={btnCls}
          >
            <Highlighter className="h-3.5 w-3.5" />
          </button>
          {openPopover === "bgColor" && (
            <div className="absolute left-0 z-30 mt-1.5 flex gap-1.5 rounded-lg border border-slate-200 bg-white p-2 shadow-lg">
              {BG_COLORS.map((color) => (
                <button
                  key={color}
                  type="button"
                  onClick={() => {
                    restoreSelection();
                    exec("hiliteColor", color);
                  }}
                  aria-label={`背景色 ${color}`}
                  style={{
                    backgroundColor:
                      color === "transparent" ? "#ffffff" : color,
                  }}
                  className="h-5 w-5 cursor-pointer rounded-full border border-slate-300 transition hover:scale-110"
                />
              ))}
            </div>
          )}
        </div>

        <button
          type="button"
          onClick={() => exec("removeFormat")}
          aria-label="清除格式"
          title="清除选中文本格式"
          className={btnCls}
        >
          <Eraser className="h-3.5 w-3.5" />
        </button>

        <div className="mx-1 h-4 w-px bg-slate-300" />

        {/* 对齐与段落 */}
        <button
          type="button"
          onClick={() => exec("justifyLeft")}
          aria-label="左对齐"
          title="左对齐"
          className={btnCls}
        >
          <AlignLeft className="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          onClick={() => exec("justifyCenter")}
          aria-label="居中对齐"
          title="居中对齐"
          className={btnCls}
        >
          <AlignCenter className="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          onClick={() => exec("justifyRight")}
          aria-label="右对齐"
          title="右对齐"
          className={btnCls}
        >
          <AlignRight className="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          onClick={() => exec("insertUnorderedList")}
          aria-label="无序列表"
          title="无序列表"
          className={btnCls}
        >
          <List className="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          onClick={() => exec("insertOrderedList")}
          aria-label="有序列表"
          title="有序列表"
          className={btnCls}
        >
          <ListOrdered className="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          onClick={() => exec("formatBlock", "BLOCKQUOTE")}
          aria-label="引用块"
          title="引用块"
          className={btnCls}
        >
          <Quote className="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          onClick={() => exec("insertHorizontalRule")}
          aria-label="插入分割线"
          title="插入分割线"
          className={btnCls}
        >
          <Minus className="h-3.5 w-3.5" />
        </button>

        <div className="mx-1 h-4 w-px bg-slate-300" />

        {/* 富媒体插入：图片 / 链接 / 表格 / 附件 */}
        <button
          type="button"
          onClick={() => {
            saveSelection();
            imageInputRef.current?.click();
          }}
          title="插入正文图片（也支持直接粘贴或拖拽图片）"
          className="inline-flex cursor-pointer items-center gap-1 rounded px-2 py-1 text-xs font-medium text-slate-700 transition hover:bg-slate-200/80"
        >
          <ImagePlus className="h-3.5 w-3.5 text-blue-600" />
          图片
        </button>

        <div className="relative">
          <button
            type="button"
            onClick={() => {
              saveSelection();
              const selectedText = window.getSelection()?.toString() ?? "";
              setLinkText(selectedText);
              setOpenPopover((v) => (v === "link" ? null : "link"));
            }}
            title="插入超链接"
            className="inline-flex cursor-pointer items-center gap-1 rounded px-2 py-1 text-xs font-medium text-slate-700 transition hover:bg-slate-200/80"
          >
            <Link2 className="h-3.5 w-3.5" />
            链接
          </button>
          {openPopover === "link" && (
            <div className="absolute right-0 z-30 mt-1.5 w-72 space-y-2 rounded-lg border border-slate-200 bg-white p-3 shadow-xl">
              <div className="text-xs font-semibold text-slate-800">
                插入超链接
              </div>
              <input
                type="text"
                value={linkText}
                onChange={(e) => setLinkText(e.target.value)}
                placeholder="显示文字（留空则显示网址）"
                className="w-full rounded border border-slate-300 px-2.5 py-1.5 text-xs outline-none focus:border-blue-500"
              />
              <input
                type="url"
                value={linkUrl}
                onChange={(e) => setLinkUrl(e.target.value)}
                placeholder="https://example.com"
                className="w-full rounded border border-slate-300 px-2.5 py-1.5 text-xs outline-none focus:border-blue-500"
              />
              <div className="flex justify-end gap-1.5">
                <button
                  type="button"
                  onClick={() => setOpenPopover(null)}
                  className="cursor-pointer rounded px-2.5 py-1 text-xs text-slate-600 hover:bg-slate-100"
                >
                  取消
                </button>
                <button
                  type="button"
                  onClick={handleInsertLink}
                  className="cursor-pointer rounded bg-blue-600 px-2.5 py-1 text-xs font-medium text-white hover:bg-blue-700"
                >
                  插入
                </button>
              </div>
            </div>
          )}
        </div>

        <div className="relative">
          <button
            type="button"
            onClick={() => {
              saveSelection();
              setOpenPopover((v) => (v === "table" ? null : "table"));
            }}
            title="插入表格"
            className="inline-flex cursor-pointer items-center gap-1 rounded px-2 py-1 text-xs font-medium text-slate-700 transition hover:bg-slate-200/80"
          >
            <TableIcon className="h-3.5 w-3.5" />
            表格
          </button>
          {openPopover === "table" && (
            <div className="absolute right-0 z-30 mt-1.5 w-56 space-y-2.5 rounded-lg border border-slate-200 bg-white p-3 shadow-xl">
              <div className="text-xs font-semibold text-slate-800">
                插入表格
              </div>
              <div className="grid grid-cols-2 gap-2 text-xs">
                <label className="flex flex-col gap-1 text-slate-600">
                  行数
                  <input
                    type="number"
                    min={1}
                    max={12}
                    value={tableRows}
                    onChange={(e) => setTableRows(Number(e.target.value))}
                    className="rounded border border-slate-300 px-2 py-1 text-xs"
                  />
                </label>
                <label className="flex flex-col gap-1 text-slate-600">
                  列数
                  <input
                    type="number"
                    min={1}
                    max={8}
                    value={tableCols}
                    onChange={(e) => setTableCols(Number(e.target.value))}
                    className="rounded border border-slate-300 px-2 py-1 text-xs"
                  />
                </label>
              </div>
              <div className="flex justify-end gap-1.5">
                <button
                  type="button"
                  onClick={() => setOpenPopover(null)}
                  className="cursor-pointer rounded px-2.5 py-1 text-xs text-slate-600 hover:bg-slate-100"
                >
                  取消
                </button>
                <button
                  type="button"
                  onClick={handleInsertTable}
                  className="cursor-pointer rounded bg-blue-600 px-2.5 py-1 text-xs font-medium text-white hover:bg-blue-700"
                >
                  插入
                </button>
              </div>
            </div>
          )}
        </div>

        <button
          type="button"
          onClick={onPickAttachments}
          title="添加邮件附件"
          className="inline-flex cursor-pointer items-center gap-1 rounded px-2 py-1 text-xs font-medium text-slate-700 transition hover:bg-slate-200/80"
        >
          <Paperclip className="h-3.5 w-3.5" />
          附件
        </button>
      </div>

      {/* 可滚动正文与引用原文区域 */}
      <div className="flex-1 overflow-y-auto">
        {/* 富媒体正文编辑区（支持粘贴截图与拖拽图片） */}
        <div
          onDragOver={(e) => {
            e.preventDefault();
            setIsDraggingImage(true);
          }}
          onDragLeave={() => setIsDraggingImage(false)}
          onDrop={handleDrop}
          className={`relative px-6 py-5 transition ${
            isDraggingImage ? "bg-blue-50/60 ring-2 ring-inset ring-blue-400" : ""
          }`}
        >
          <div
            ref={editorRef}
            contentEditable
            suppressContentEditableWarning
            onPaste={handlePaste}
            onClick={() => {
              if (openPopover) setOpenPopover(null);
            }}
            data-placeholder={placeholder}
            className="mail-editor min-h-56 whitespace-pre-wrap text-sm leading-relaxed text-slate-900 outline-none"
          />
        </div>
        {children}
      </div>
    </div>
  );
}
