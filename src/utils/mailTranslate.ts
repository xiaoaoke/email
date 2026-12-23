const SKIP_TAGS = new Set([
  "STYLE",
  "SCRIPT",
  "NOSCRIPT",
  "CODE",
  "PRE",
  "SVG",
  "TITLE",
  "HEAD",
]);

function isSkippableText(text: string): boolean {
  const trimmed = text.trim();
  if (trimmed.length < 2) return true;
  // 纯数字、标点、符号、日期或货币不翻译
  if (!/[A-Za-z\u00C0-\u024F\u0400-\u04FF\u3040-\u30FF\uAC00-\uD7AF]/.test(trimmed)) {
    return true;
  }
  // 纯 URL 或纯邮箱地址不翻译
  if (/^(https?:\/\/\S+|mailto:\S+|[\w.+-]+@[\w.-]+\.[A-Za-z]{2,})$/i.test(trimmed)) {
    return true;
  }
  return false;
}

/**
 * 在本地粗判邮件是否为外文（以英/欧/日/韩等非中文为主），用于显示柔和的「翻译为中文」引导条
 */
export function isLikelyForeignMail(
  subject: string,
  plainText: string | null,
  htmlText: string | null
): boolean {
  let bodySample = (plainText ?? "").trim();
  if (!bodySample && htmlText) {
    try {
      const doc = new DOMParser().parseFromString(htmlText, "text/html");
      doc
        .querySelectorAll("style, script, head, title, noscript")
        .forEach((el) => el.remove());
      bodySample = (doc.body?.textContent ?? "").trim();
    } catch {
      bodySample = "";
    }
  }
  const combined = `${subject}\n${bodySample}`.slice(0, 3000);
  const cjkCount = (combined.match(/[\u4E00-\u9FFF]/g) ?? []).length;
  const foreignCount = (
    combined.match(/[A-Za-z\u00C0-\u024F\u0400-\u04FF\u3040-\u30FF\uAC00-\uD7AF]/g) ?? []
  ).length;

  // 外文字母达到一定量，且中文极少或明显少于外文词量
  if (foreignCount < 24) return false;
  if (cjkCount === 0) return true;
  return cjkCount < 10 && foreignCount > cjkCount * 6;
}

export interface HtmlTranslationPlan {
  texts: string[];
  render: (translations: string[], mode: "translated" | "bilingual") => string;
}

/**
 * 提取已清洗 HTML 文档中所有可见文本节点，并返回保留完整原样式的译文/双语渲染器
 */
export function buildHtmlTranslationPlan(sanitizedFullHtml: string): HtmlTranslationPlan {
  const parser = new DOMParser();
  const baseDoc = parser.parseFromString(sanitizedFullHtml, "text/html");
  const texts: string[] = [];

  const collectTextNodes = (doc: Document): Text[] => {
    const nodes: Text[] = [];
    if (!doc.body) return nodes;
    const walker = doc.createTreeWalker(doc.body, NodeFilter.SHOW_TEXT);
    let current = walker.nextNode();
    while (current) {
      const textNode = current as Text;
      const parentTag = textNode.parentElement?.tagName ?? "";
      if (!SKIP_TAGS.has(parentTag)) {
        const val = textNode.nodeValue ?? "";
        if (!isSkippableText(val)) {
          nodes.push(textNode);
        }
      }
      current = walker.nextNode();
    }
    return nodes;
  };

  for (const node of collectTextNodes(baseDoc)) {
    texts.push((node.nodeValue ?? "").trim());
  }

  return {
    texts,
    render(translations, mode) {
      const doc = parser.parseFromString(sanitizedFullHtml, "text/html");
      const nodes = collectTextNodes(doc);
      const count = Math.min(nodes.length, translations.length);
      for (let i = 0; i < count; i++) {
        const node = nodes[i];
        const origRaw = node.nodeValue ?? "";
        const translated = (translations[i] ?? "").trim();
        if (!translated || translated === origRaw.trim()) continue;

        if (mode === "translated") {
          const leading = origRaw.match(/^\s*/)?.[0] ?? "";
          const trailing = origRaw.match(/\s*$/)?.[0] ?? "";
          node.nodeValue = `${leading}${translated}${trailing}`;
        } else {
          // 双语对照：保留原文节点，并在其后插入浅蓝译文标注
          const span = doc.createElement("span");
          span.setAttribute("data-juyou-tr", "1");
          span.style.display = "inline-block";
          span.style.marginLeft = "4px";
          span.style.marginTop = "2px";
          span.style.padding = "1px 6px";
          span.style.borderRadius = "4px";
          span.style.background = "#eff6ff";
          span.style.color = "#1d4ed8";
          span.style.fontSize = "0.94em";
          span.style.lineHeight = "1.5";
          span.textContent = translated;
          node.parentNode?.insertBefore(span, node.nextSibling);
        }
      }
      return `<!doctype html>\n${doc.documentElement.outerHTML}`;
    },
  };
}

export interface PlainTranslationPlan {
  texts: string[];
  render: (translations: string[], mode: "translated" | "bilingual") => string;
}

export function buildPlainTranslationPlan(plainText: string): PlainTranslationPlan {
  const lines = plainText.split(/\r?\n/);
  const translatableIndices: number[] = [];
  const texts: string[] = [];

  lines.forEach((line, idx) => {
    if (!isSkippableText(line)) {
      translatableIndices.push(idx);
      texts.push(line.trim());
    }
  });

  return {
    texts,
    render(translations, mode) {
      const out = [...lines];
      const count = Math.min(translatableIndices.length, translations.length);
      for (let i = 0; i < count; i++) {
        const lineIdx = translatableIndices[i];
        const orig = lines[lineIdx];
        const tr = (translations[i] ?? "").trim();
        if (!tr || tr === orig.trim()) continue;
        if (mode === "translated") {
          const indent = orig.match(/^\s*/)?.[0] ?? "";
          out[lineIdx] = `${indent}${tr}`;
        } else {
          out[lineIdx] = `${orig}\n↳ ${tr}`;
        }
      }
      return out.join("\n");
    },
  };
}
