use crate::core::{keyring, proxy};
use crate::storage::db::Database;
use anyhow::{anyhow, Context, Result};
use futures::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use url::Url;

const KEYRING_TRANSLATE_API_KEY: &str = "translate_openai_api_key";
const MAX_BATCH_ITEMS: usize = 30;
const MAX_BATCH_CHARS: usize = 3800;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationSettings {
    /// "free"（默认免配置免费翻译） | "openai"（自定义 OpenAI 兼容 API / 本地 Ollama）
    pub provider: String,
    pub api_base_url: String,
    pub api_key: String,
    pub model: String,
    pub target_lang: String,
}

impl Default for TranslationSettings {
    fn default() -> Self {
        Self {
            provider: "free".to_string(),
            api_base_url: "https://api.deepseek.com/v1".to_string(),
            api_key: String::new(),
            model: "deepseek-chat".to_string(),
            target_lang: "zh-CN".to_string(),
        }
    }
}

pub fn load_translation_settings(db: &Database) -> TranslationSettings {
    let def = TranslationSettings::default();
    let provider = db
        .get_setting("translate_provider")
        .ok()
        .flatten()
        .filter(|v| v == "free" || v == "openai")
        .unwrap_or(def.provider);
    let api_base_url = db
        .get_setting("translate_api_base_url")
        .ok()
        .flatten()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or(def.api_base_url);
    let model = db
        .get_setting("translate_model")
        .ok()
        .flatten()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or(def.model);
    let target_lang = db
        .get_setting("translate_target_lang")
        .ok()
        .flatten()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or(def.target_lang);
    let api_key = keyring::get_password(KEYRING_TRANSLATE_API_KEY).unwrap_or_default();

    TranslationSettings {
        provider,
        api_base_url,
        api_key,
        model,
        target_lang,
    }
}

pub fn validate_translation_settings(cfg: &TranslationSettings) -> Result<()> {
    match cfg.provider.as_str() {
        "free" => Ok(()),
        "openai" => {
            let raw_url = cfg.api_base_url.trim();
            if raw_url.is_empty() {
                return Err(anyhow!("自定义 AI 翻译必须填写 API Base URL"));
            }
            let parsed = Url::parse(raw_url)
                .with_context(|| format!("翻译 API Base URL 格式无效: {raw_url}"))?;
            let scheme = parsed.scheme().to_ascii_lowercase();
            if scheme != "http" && scheme != "https" {
                return Err(anyhow!("翻译 API 仅支持 http:// 或 https:// 协议"));
            }
            if parsed.host_str().is_none() {
                return Err(anyhow!("翻译 API Base URL 缺少主机名"));
            }
            if cfg.model.trim().is_empty() {
                return Err(anyhow!("自定义 AI 翻译必须填写模型名称（如 deepseek-chat / gpt-4o-mini）"));
            }
            Ok(())
        }
        other => Err(anyhow!("不支持的翻译引擎类型: {other}")),
    }
}

pub fn save_translation_settings(db: &Database, cfg: &TranslationSettings) -> Result<()> {
    validate_translation_settings(cfg)?;
    db.set_setting("translate_provider", cfg.provider.trim())?;
    db.set_setting("translate_api_base_url", cfg.api_base_url.trim())?;
    db.set_setting("translate_model", cfg.model.trim())?;
    let target = if cfg.target_lang.trim().is_empty() {
        "zh-CN"
    } else {
        cfg.target_lang.trim()
    };
    db.set_setting("translate_target_lang", target)?;

    let key = cfg.api_key.trim();
    if key.is_empty() {
        let _ = keyring::delete_password(KEYRING_TRANSLATE_API_KEY);
    } else {
        keyring::save_password(KEYRING_TRANSLATE_API_KEY, key)?;
    }
    Ok(())
}

/// 生成引擎缓存标识（当用户切换引擎或目标语言时缓存自动隔离）
pub fn engine_cache_key(cfg: &TranslationSettings) -> String {
    if cfg.provider == "openai" {
        format!("openai:{}:{}", cfg.model.trim(), cfg.target_lang.trim())
    } else {
        format!("free:{}", cfg.target_lang.trim())
    }
}

/// 按段数与字符数上限自动切分批次，确保每次请求长度可控且结果一一对应
pub fn split_into_batches(items: &[String]) -> Vec<Vec<String>> {
    let mut batches: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut current_chars = 0usize;

    for item in items {
        let len = item.chars().count();
        if !current.is_empty()
            && (current.len() >= MAX_BATCH_ITEMS || current_chars + len > MAX_BATCH_CHARS)
        {
            batches.push(std::mem::take(&mut current));
            current_chars = 0;
        }
        current.push(item.clone());
        current_chars += len;
    }
    if !current.is_empty() {
        batches.push(current);
    }
    batches
}

/// 批量翻译文本段落，返回与输入长度严格一致的译文列表
pub async fn translate_texts(
    cfg: &TranslationSettings,
    proxy_cfg: &proxy::ProxyConfig,
    texts: &[String],
) -> Result<Vec<String>> {
    if texts.is_empty() {
        return Ok(vec![]);
    }
    validate_translation_settings(cfg)?;
    let client = proxy::build_http_client(Some(proxy_cfg))?;

    let batches = split_into_batches(texts);
    let mut out = Vec::with_capacity(texts.len());

    for batch in batches {
        let translated = if cfg.provider == "openai" {
            translate_batch_openai(&client, cfg, &batch).await?
        } else {
            // 默认免配置通道：优先微软 Edge 翻译，失败时自动回退 Google 免费翻译
            match translate_batch_edge(&client, &batch, &cfg.target_lang).await {
                Ok(res) => res,
                Err(edge_err) => translate_batch_google(&client, &batch, &cfg.target_lang)
                    .await
                    .with_context(|| {
                        format!("免费翻译通道暂不可用（微软通道: {edge_err:#}）")
                    })?,
            }
        };
        if translated.len() != batch.len() {
            return Err(anyhow!(
                "翻译返回段落数量不匹配（期望 {} 段，实际 {} 段）",
                batch.len(),
                translated.len()
            ));
        }
        out.extend(translated);
    }

    Ok(out)
}

async fn translate_batch_edge(
    client: &reqwest::Client,
    batch: &[String],
    target_lang: &str,
) -> Result<Vec<String>> {
    let token = client
        .get("https://edge.microsoft.com/translate/auth")
        .header(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36 Edg/124.0.0.0",
        )
        .send()
        .await
        .context("获取微软免费翻译令牌失败")?
        .error_for_status()
        .context("微软免费翻译鉴权返回错误状态")?
        .text()
        .await
        .context("读取微软翻译令牌失败")?;

    let to_code = match target_lang {
        "zh-CN" | "zh" | "zh-Hans" => "zh-Hans",
        "zh-TW" | "zh-Hant" => "zh-Hant",
        other => other,
    };

    let body: Vec<Value> = batch.iter().map(|t| json!({ "Text": t })).collect();
    let resp = client
        .post(format!(
            "https://api-edge.cognitive.microsofttranslator.com/translate?from=&to={to_code}&api-version=3.0&includeSentenceLength=false"
        ))
        .bearer_auth(token.trim())
        .json(&body)
        .send()
        .await
        .context("请求微软翻译接口失败")?
        .error_for_status()
        .context("微软翻译接口返回异常状态")?
        .json::<Value>()
        .await
        .context("解析微软翻译响应失败")?;

    let arr = resp
        .as_array()
        .ok_or_else(|| anyhow!("微软翻译响应格式不是数组"))?;
    let mut results = Vec::with_capacity(arr.len());
    for item in arr {
        let text = item
            .get("translations")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|t| t.get("text"))
            .and_then(|s| s.as_str())
            .ok_or_else(|| anyhow!("微软翻译条目缺少译文字段"))?;
        results.push(text.to_string());
    }
    Ok(results)
}

async fn translate_batch_google(
    client: &reqwest::Client,
    batch: &[String],
    target_lang: &str,
) -> Result<Vec<String>> {
    let tl = match target_lang {
        "zh" | "zh-Hans" => "zh-CN",
        other => other,
    };
    let mut results = Vec::with_capacity(batch.len());
    for text in batch {
        if text.trim().is_empty() {
            results.push(text.clone());
            continue;
        }
        let resp = client
            .get("https://translate.googleapis.com/translate_a/single")
            .query(&[
                ("client", "gtx"),
                ("sl", "auto"),
                ("tl", tl),
                ("dt", "t"),
                ("q", text.as_str()),
            ])
            .send()
            .await
            .context("请求 Google 免费翻译失败（国内网络请在设置中开启代理）")?
            .error_for_status()
            .context("Google 免费翻译返回异常状态")?
            .json::<Value>()
            .await
            .context("解析 Google 翻译响应失败")?;

        let mut joined = String::new();
        if let Some(sentences) = resp.get(0).and_then(|v| v.as_array()) {
            for seg in sentences {
                if let Some(part) = seg.get(0).and_then(|s| s.as_str()) {
                    joined.push_str(part);
                }
            }
        }
        results.push(if joined.is_empty() {
            text.clone()
        } else {
            joined
        });
    }
    Ok(results)
}

fn is_qwen_mt_model(model: &str) -> bool {
    model.trim().to_ascii_lowercase().starts_with("qwen-mt")
}

async fn translate_batch_qwen_mt(
    client: &reqwest::Client,
    endpoint: &str,
    cfg: &TranslationSettings,
    batch: &[String],
) -> Result<Vec<String>> {
    let target_lang = match cfg.target_lang.as_str() {
        "zh-TW" | "zh-Hant" => "Traditional Chinese",
        "en" | "en-US" => "English",
        "ja" => "Japanese",
        "ko" => "Korean",
        _ => "Chinese",
    };

    // 阿里云 qwen-mt-* 专用翻译模型仅支持 user 角色 + translation_options，4 并发逐段直译，零格式串位
    let results: Vec<Result<String>> = stream::iter(batch.iter().cloned())
        .map(|text| {
            let client = client.clone();
            let endpoint = endpoint.to_string();
            let model = cfg.model.trim().to_string();
            let api_key = cfg.api_key.trim().to_string();
            async move {
                if text.trim().is_empty() {
                    return Ok(text);
                }
                let payload = json!({
                    "model": model,
                    "messages": [
                        { "role": "user", "content": text }
                    ],
                    "translation_options": {
                        "source_lang": "auto",
                        "target_lang": target_lang
                    }
                });
                let mut req = client.post(&endpoint).json(&payload);
                if !api_key.is_empty() {
                    req = req.bearer_auth(&api_key);
                }
                let resp = req
                    .send()
                    .await
                    .with_context(|| format!("请求 Qwen-MT 翻译接口失败: {endpoint}"))?;
                let status = resp.status();
                let body_text = resp.text().await.unwrap_or_default();
                if !status.is_success() {
                    return Err(anyhow!(
                        "Qwen-MT 翻译返回错误 ({}): {}",
                        status.as_u16(),
                        body_text.chars().take(240).collect::<String>()
                    ));
                }
                let parsed: Value =
                    serde_json::from_str(&body_text).context("解析 Qwen-MT 响应 JSON 失败")?;
                let content = parsed
                    .get("choices")
                    .and_then(|c| c.as_array())
                    .and_then(|a| a.first())
                    .and_then(|f| f.get("message"))
                    .and_then(|m| m.get("content"))
                    .and_then(|s| s.as_str())
                    .ok_or_else(|| anyhow!("Qwen-MT 响应缺少 choices[0].message.content"))?;
                Ok(content.trim().to_string())
            }
        })
        .buffered(4)
        .collect()
        .await;

    let mut out = Vec::with_capacity(batch.len());
    for item in results {
        out.push(item?);
    }
    Ok(out)
}

async fn translate_batch_openai(
    client: &reqwest::Client,
    cfg: &TranslationSettings,
    batch: &[String],
) -> Result<Vec<String>> {
    let base = cfg.api_base_url.trim().trim_end_matches('/');
    let endpoint = if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{base}/chat/completions")
    };

    // 阿里云 qwen-mt-flash / qwen-mt-turbo / qwen-mt-plus 专用翻译模型协议适配
    if is_qwen_mt_model(&cfg.model) {
        return translate_batch_qwen_mt(client, &endpoint, cfg, batch).await;
    }

    let target_label = match cfg.target_lang.as_str() {
        "zh-CN" | "zh" | "zh-Hans" => "简体中文",
        "zh-TW" | "zh-Hant" => "繁体中文",
        other => other,
    };

    let input_json = serde_json::to_string(batch)?;
    let system_prompt = format!(
        "你是专业商务邮件翻译助手。用户会提供一个 JSON 字符串数组，请把数组中的每一项准确、自然地翻译为{target_label}。\
         严格要求：\
         1. 仅返回一个合法的 JSON 字符串数组，元素个数必须与输入数组完全一致，一一对应；\
         2. 不要输出任何解释、Markdown 代码块或额外文本；\
         3. 专有名词、人名、订单号、代码、URL 和邮箱地址保持准确原样。"
    );

    let send_chat = |use_system_role: bool| {
        let payload = if use_system_role {
            json!({
                "model": cfg.model.trim(),
                "temperature": 0.1,
                "messages": [
                    { "role": "system", "content": system_prompt },
                    { "role": "user", "content": input_json }
                ]
            })
        } else {
            json!({
                "model": cfg.model.trim(),
                "temperature": 0.1,
                "messages": [
                    { "role": "user", "content": format!("{system_prompt}\n\n待翻译 JSON 数组：\n{input_json}") }
                ]
            })
        };
        let mut req = client.post(&endpoint).json(&payload);
        if !cfg.api_key.trim().is_empty() {
            req = req.bearer_auth(cfg.api_key.trim());
        }
        req.send()
    };

    let mut resp = send_chat(true)
        .await
        .with_context(|| format!("请求自定义 AI 翻译接口失败: {endpoint}"))?;
    let mut status = resp.status();
    let mut body_text = resp.text().await.unwrap_or_default();

    // 兼容部分不支持 system role 的模型（如返回 Role must be in [user, assistant]），自动合并为单条 user 消息重试
    if status.as_u16() == 400
        && (body_text.contains("Role must be") || body_text.to_ascii_lowercase().contains("system"))
    {
        resp = send_chat(false)
            .await
            .with_context(|| format!("重试自定义 AI 翻译接口失败: {endpoint}"))?;
        status = resp.status();
        body_text = resp.text().await.unwrap_or_default();
    }

    if !status.is_success() {
        return Err(anyhow!(
            "自定义 AI 翻译返回错误 ({}): {}",
            status.as_u16(),
            body_text.chars().take(240).collect::<String>()
        ));
    }

    let parsed: Value = serde_json::from_str(&body_text).context("解析 AI 翻译响应 JSON 失败")?;
    let content = parsed
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .and_then(|f| f.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(|s| s.as_str())
        .ok_or_else(|| anyhow!("AI 翻译响应缺少 choices[0].message.content"))?;

    parse_json_string_array(content)
}

fn parse_json_string_array(raw: &str) -> Result<Vec<String>> {
    let trimmed = raw.trim();
    if let Ok(arr) = serde_json::from_str::<Vec<String>>(trimmed) {
        return Ok(arr);
    }
    // 兼容部分模型包裹 ```json ... ``` 的情况，提取首尾方括号
    if let (Some(start), Some(end)) = (trimmed.find('['), trimmed.rfind(']')) {
        if start < end {
            if let Ok(arr) = serde_json::from_str::<Vec<String>>(&trimmed[start..=end]) {
                return Ok(arr);
            }
        }
    }
    Err(anyhow!("AI 返回的译文不是有效的 JSON 字符串数组"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_translation_settings_checks_provider_and_url() {
        assert!(validate_translation_settings(&TranslationSettings::default()).is_ok());

        assert!(validate_translation_settings(&TranslationSettings {
            provider: "openai".to_string(),
            api_base_url: "ftp://bad.host".to_string(),
            api_key: String::new(),
            model: "gpt-4o-mini".to_string(),
            target_lang: "zh-CN".to_string(),
        })
        .is_err());

        assert!(validate_translation_settings(&TranslationSettings {
            provider: "openai".to_string(),
            api_base_url: "http://127.0.0.1:11434/v1".to_string(),
            api_key: String::new(),
            model: "qwen2.5:7b".to_string(),
            target_lang: "zh-CN".to_string(),
        })
        .is_ok());
    }

    #[test]
    fn split_into_batches_respects_count_and_char_limits() {
        let items: Vec<String> = (0..65).map(|i| format!("Line {i}")).collect();
        let batches = split_into_batches(&items);
        assert_eq!(batches.len(), 3);
        assert_eq!(batches[0].len(), 30);
        assert_eq!(batches[1].len(), 30);
        assert_eq!(batches[2].len(), 5);
    }

    #[test]
    fn parse_json_string_array_handles_markdown_fence() {
        let fenced = "```json\n[\"你好\", \"世界\"]\n```";
        let arr = parse_json_string_array(fenced).unwrap();
        assert_eq!(arr, vec!["你好".to_string(), "世界".to_string()]);
    }
}
