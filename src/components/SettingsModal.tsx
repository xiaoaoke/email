import { useEffect, useRef, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { check, type Update } from "@tauri-apps/plugin-updater";
import {
  Bell,
  Download,
  FileSignature,
  Globe,
  HardDrive,
  Image,
  KeyRound,
  Languages,
  Loader2,
  Power,
  RefreshCw,
  Save,
  Shield,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import {
  clearLocalCache,
  exportConfigBundle,
  getAppPreferences,
  getCacheStats,
  getNetworkOAuthSettings,
  getTranslationSettings,
  importConfigBundle,
  listAccounts,
  readBackupFile,
  saveAppPreferences,
  saveNetworkOAuthSettings,
  saveTranslationSettings,
  writeBackupFile,
  type Account,
  type CacheStats,
  type ExportedConfigBundle,
  type NetworkOAuthSettings,
} from "../api/client";
import {
  decryptBackupEnvelope,
  encryptBackupText,
  isEncryptedBackupEnvelope,
} from "../utils/backupCrypto";

interface SettingsModalProps {
  open: boolean;
  accounts: Account[];
  autoLoadRemoteImages: boolean;
  onChangeAutoLoadRemoteImages: (next: boolean) => void;
  notifySoundEnabled: boolean;
  onChangeNotifySoundEnabled: (next: boolean) => void;
  mailSignature: string;
  onChangeMailSignature: (next: string) => void;
  accountSignatures: Record<string, string>;
  onChangeAccountSignatures: (next: Record<string, string>) => void;
  onClose: () => void;
  onSaved: (msg: string) => void;
  onImported?: () => void;
  onFoundUpdate?: (update: Update) => void;
}

function formatCacheSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export default function SettingsModal({
  open,
  accounts,
  autoLoadRemoteImages,
  onChangeAutoLoadRemoteImages,
  notifySoundEnabled,
  onChangeNotifySoundEnabled,
  mailSignature,
  onChangeMailSignature,
  accountSignatures,
  onChangeAccountSignatures,
  onClose,
  onSaved,
  onImported,
  onFoundUpdate,
}: SettingsModalProps) {
  const [proxyEnabled, setProxyEnabled] = useState(false);
  const [proxyUrl, setProxyUrl] = useState("http://127.0.0.1:7890");
  const [msClientId, setMsClientId] = useState("");
  const [googleClientId, setGoogleClientId] = useState("");
  const [googleClientSecret, setGoogleClientSecret] = useState("");
  const [remoteImagesDraft, setRemoteImagesDraft] = useState(autoLoadRemoteImages);
  const [soundDraft, setSoundDraft] = useState(notifySoundEnabled);
  const [autostartDraft, setAutostartDraft] = useState(false);
  const [popupDraft, setPopupDraft] = useState(true);
  const [syncIntervalDraft, setSyncIntervalDraft] = useState(20);
  const [signatureTarget, setSignatureTarget] = useState<string>("__global__");
  const [signatureDraft, setSignatureDraft] = useState(mailSignature);
  const [accountSigsDraft, setAccountSigsDraft] =
    useState<Record<string, string>>(accountSignatures);
  const [cacheStats, setCacheStats] = useState<CacheStats | null>(null);
  const [clearingCache, setClearingCache] = useState(false);
  const [backupPassword, setBackupPassword] = useState("");
  const [exportingBackup, setExportingBackup] = useState(false);
  const [importingBackup, setImportingBackup] = useState(false);
  const [translateProvider, setTranslateProvider] = useState<"free" | "openai">("free");
  const [translateApiBase, setTranslateApiBase] = useState("https://api.deepseek.com/v1");
  const [translateApiKey, setTranslateApiKey] = useState("");
  const [translateModel, setTranslateModel] = useState("deepseek-chat");
  const [appVersion, setAppVersion] = useState("0.4.0");
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [saving, setSaving] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const modalRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    setNotice(null);
    setErrorMsg(null);
    setRemoteImagesDraft(autoLoadRemoteImages);
    setSoundDraft(notifySoundEnabled);
    setSignatureTarget("__global__");
    setSignatureDraft(mailSignature);
    setAccountSigsDraft(accountSignatures);
    void getNetworkOAuthSettings()
      .then((s) => {
        setProxyEnabled(s.proxy.enabled);
        setProxyUrl(s.proxy.enabled ? s.proxy.url : s.proxy.url || "http://127.0.0.1:7890");
        if (s.proxy.enabled && !s.proxy.url) {
          setErrorMsg("已启用的代理地址无效，请重新填写不含认证信息的地址或关闭代理。");
        }
        setMsClientId(s.oauth.microsoftClientId);
        setGoogleClientId(s.oauth.googleClientId);
        setGoogleClientSecret(s.oauth.googleClientSecret);
      })
      .catch((err) => setErrorMsg(String(err)));
    void getAppPreferences()
      .then((p) => {
        setAutostartDraft(p.autostart);
        setPopupDraft(p.notifyPopupEnabled);
        setSyncIntervalDraft(p.syncIntervalSecs || 20);
      })
      .catch(() => {});
    void getCacheStats()
      .then((c) => setCacheStats(c))
      .catch(() => {});
    void getTranslationSettings()
      .then((t) => {
        setTranslateProvider(t.provider === "openai" ? "openai" : "free");
        setTranslateApiBase(t.apiBaseUrl || "https://api.deepseek.com/v1");
        setTranslateApiKey(t.apiKey || "");
        setTranslateModel(t.model || "deepseek-chat");
      })
      .catch(() => {});
    void getVersion()
      .then((v) => setAppVersion(v))
      .catch(() => {});
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const focusableSelector =
      'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';
    const focusTimer = window.setTimeout(() => {
      const root = modalRef.current;
      if (!root) return;
      const first = root.querySelector<HTMLElement>(focusableSelector);
      first?.focus();
    }, 0);
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !saving) {
        onClose();
        return;
      }
      if (e.key === "Tab") {
        const root = modalRef.current;
        if (!root) return;
        const focusables = Array.from(
          root.querySelectorAll<HTMLElement>(focusableSelector)
        ).filter((el) => el.offsetParent !== null);
        if (focusables.length === 0) return;
        const first = focusables[0];
        const last = focusables[focusables.length - 1];
        const active = document.activeElement as HTMLElement | null;
        if (e.shiftKey) {
          if (!active || active === first || !root.contains(active)) {
            e.preventDefault();
            last.focus();
          }
        } else if (!active || active === last || !root.contains(active)) {
          e.preventDefault();
          first.focus();
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.clearTimeout(focusTimer);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [open, saving, onClose]);

  if (!open) return null;

  const handleExportConfig = async () => {
    setNotice(null);
    setErrorMsg(null);
    const pwd = backupPassword.trim();
    if (!pwd) {
      const okPlain = window.confirm(
        "未填写备份加密密码，将导出包含邮箱授权码/令牌的明文 JSON 文件。\n\n请妥善保管导出文件，切勿发送给他人或上传公网！确定继续导出明文吗？"
      );
      if (!okPlain) return;
    }
    const today = new Date().toISOString().slice(0, 10).replace(/-/g, "");
    setExportingBackup(true);
    try {
      const bundle = await exportConfigBundle();
      const accountSignaturesByEmail: Record<string, string> = {};
      for (const acc of accounts) {
        const sig = accountSigsDraft[acc.id];
        if (typeof sig === "string" && sig.trim().length > 0) {
          accountSignaturesByEmail[acc.email.toLowerCase()] = sig;
        }
      }
      const fullPayload = {
        ...bundle,
        mailSignature: signatureDraft,
        accountSignaturesByEmail,
      };
      const plainJson = JSON.stringify(fullPayload, null, 2);
      const output = pwd
        ? await encryptBackupText(plainJson, pwd)
        : plainJson;
      const dest = await writeBackupFile(today, output);
      if (!dest) return;
      const missing = bundle.missingCredentialEmails ?? [];
      if (missing.length > 0) {
        const warnText = `备份已保存至 ${dest}，但以下 ${missing.length} 个账号未能读取到系统凭据（换机导入后需重新填写授权码或重新授权）：\n${missing.join("、")}`;
        setErrorMsg(warnText);
        setNotice(
          `已导出 ${bundle.accounts.length} 个账号（注意：${missing.length} 个账号缺少凭据）`
        );
      } else {
        setNotice(
          pwd
            ? `已加密导出 ${bundle.accounts.length} 个账号及全部配置至 ${dest}`
            : `已导出 ${bundle.accounts.length} 个账号及全部配置至 ${dest}`
        );
      }
    } catch (err) {
      setErrorMsg(`导出配置失败：${String(err)}`);
    } finally {
      setExportingBackup(false);
    }
  };

  const handleImportConfig = async () => {
    setNotice(null);
    setErrorMsg(null);
    setImportingBackup(true);
    try {
      const rawText = await readBackupFile();
      if (rawText === null) return;
      const parsedUnknown: unknown = JSON.parse(rawText);
      let plainJson = rawText;

      if (isEncryptedBackupEnvelope(parsedUnknown)) {
        const pwd =
          backupPassword.trim() ||
          window.prompt("该备份文件已加密，请输入导出时设置的备份密码：")?.trim() ||
          "";
        if (!pwd) {
          setErrorMsg("已取消导入：未输入备份解密密码");
          return;
        }
        plainJson = await decryptBackupEnvelope(parsedUnknown, pwd);
      }

      const data = JSON.parse(plainJson) as Partial<ExportedConfigBundle> & {
        mailSignature?: string;
        accountSignaturesByEmail?: Record<string, string>;
      };
      if (!data || !Array.isArray(data.accounts)) {
        throw new Error("备份文件格式无效，缺少 accounts 字段");
      }

      // 仅传递备份文件中实际存在的 proxy / oauth 字段，绝不为空缺字段补默认值覆盖现有配置
      const summary = await importConfigBundle({
        version: data.version || "0.3.0",
        exportedAt: data.exportedAt || 0,
        accounts: data.accounts,
        proxy: data.proxy,
        oauth: data.oauth,
      });
      if (typeof data.mailSignature === "string") {
        setSignatureDraft(data.mailSignature);
        onChangeMailSignature(data.mailSignature);
      }
      if (
        data.accountSignaturesByEmail &&
        typeof data.accountSignaturesByEmail === "object"
      ) {
        try {
          const latestAccounts = await listAccounts();
          const mergedSigs: Record<string, string> = { ...accountSigsDraft };
          for (const acc of latestAccounts) {
            const sig =
              data.accountSignaturesByEmail[acc.email.toLowerCase()] ??
              data.accountSignaturesByEmail[acc.email];
            if (typeof sig === "string" && sig.trim().length > 0) {
              mergedSigs[acc.id] = sig;
            }
          }
          setAccountSigsDraft(mergedSigs);
          onChangeAccountSignatures(mergedSigs);
        } catch {
          // 忽略签名映射失败
        }
      }
      if (summary.proxyUpdated && data.proxy) {
        setProxyEnabled(data.proxy.enabled);
        setProxyUrl(data.proxy.url || "http://127.0.0.1:7890");
      }
      if (summary.oauthUpdated && data.oauth) {
        setMsClientId(data.oauth.microsoftClientId || "");
        setGoogleClientId(data.oauth.googleClientId || "");
        setGoogleClientSecret(data.oauth.googleClientSecret || "");
      }
      onImported?.();
      const reauthList = summary.needReauthEmails ?? [];
      if (reauthList.length > 0) {
        setErrorMsg(
          `以下 ${reauthList.length} 个已导入账号缺少凭据，请在左侧点击编辑账号补充授权码或重新授权：${reauthList.join("、")}`
        );
      }
      setNotice(
        `导入完成：新增 ${summary.importedCount} 个账号${summary.skippedCount > 0 ? `，跳过已存在/无效 ${summary.skippedCount} 个` : ""}${reauthList.length > 0 ? `（其中 ${reauthList.length} 个需重新授权）` : ""}`
      );
    } catch (err) {
      setErrorMsg(`导入配置失败：${String(err)}`);
    } finally {
      setImportingBackup(false);
    }
  };

  const handleClearCache = async () => {
    if (
      !window.confirm(
        "确定清理本地缓存的邮件正文和附件吗？草稿引用的附件、账号、文件夹和邮件列表会保留。重开邮件时会按需加载。"
      )
    ) {
      return;
    }
    setClearingCache(true);
    setNotice(null);
    setErrorMsg(null);
    try {
      const res = await clearLocalCache();
      const remBytes = res.remainingBytes ?? 0;
      const remFiles = res.remainingFileCount ?? 0;
      setCacheStats({
        totalBytes: remBytes,
        fileCount: remFiles,
        remainingBytes: remBytes,
        remainingFileCount: remFiles,
      });
      const protectedCount = res.protectedFileCount ?? 0;
      const failed = remFiles - protectedCount;
      const summary = "已清理 " + res.fileCount + " 个缓存文件，释放 " + formatCacheSize(res.totalBytes);
      const retained = protectedCount ? "。已为草稿保留 " + protectedCount + " 个附件" : "";
      if (failed > 0) {
        setErrorMsg(summary + retained + "。另有 " + failed + " 个文件未能删除，请检查占用或权限后重试。");
      } else {
        setNotice(summary + retained);
      }
    } catch (err) {
      setErrorMsg(`清理缓存失败：${String(err)}`);
    } finally {
      setClearingCache(false);
    }
  };

  const handleCheckUpdate = async () => {
    setCheckingUpdate(true);
    setNotice(null);
    setErrorMsg(null);
    try {
      const update = await check();
      if (update) {
        onClose();
        onFoundUpdate?.(update);
      } else {
        setNotice(`当前 v${appVersion} 已是最新版本`);
      }
    } catch (err) {
      setErrorMsg(`检查更新失败（请确认网络通畅或更新服务 ff.dyxiu.cn 已就绪）：${String(err)}`);
    } finally {
      setCheckingUpdate(false);
    }
  };

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    setNotice(null);
    setErrorMsg(null);
    const trimmedProxyUrl = proxyUrl.trim();
    if (proxyEnabled && !trimmedProxyUrl) {
      setErrorMsg("已启用本地代理，请填写有效的代理地址（例如 http://127.0.0.1:7890）或关闭代理开关");
      return;
    }
    setSaving(true);
    try {
      const payload: NetworkOAuthSettings = {
        proxy: {
          enabled: proxyEnabled,
          url: trimmedProxyUrl,
        },
        oauth: {
          microsoftClientId: msClientId.trim(),
          googleClientId: googleClientId.trim(),
          googleClientSecret: googleClientSecret.trim(),
        },
      };
      await saveNetworkOAuthSettings(payload);
      await saveTranslationSettings({
        provider: translateProvider,
        apiBaseUrl: translateApiBase.trim(),
        apiKey: translateApiKey.trim(),
        model: translateModel.trim(),
        targetLang: "zh-CN",
      });
      await saveAppPreferences({
        autostart: autostartDraft,
        notifyPopupEnabled: popupDraft,
        syncIntervalSecs: syncIntervalDraft,
      });
      onChangeAutoLoadRemoteImages(remoteImagesDraft);
      onChangeNotifySoundEnabled(soundDraft);
      onChangeMailSignature(signatureDraft);
      onChangeAccountSignatures(accountSigsDraft);
      onSaved("全部偏好、代理、签名与提醒设置已保存");
      onClose();
    } catch (err) {
      setErrorMsg(String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div
      ref={modalRef}
      className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4 backdrop-blur-[1px]"
      role="dialog"
      aria-modal="true"
      aria-labelledby="settings-modal-title"
    >
      <form
        onSubmit={handleSave}
        className="flex max-h-[calc(100vh-2rem)] w-full max-w-lg flex-col rounded-xl border border-slate-200 bg-white shadow-xl"
      >
        <div className="flex items-center justify-between border-b border-slate-100 px-5 py-4">
          <h2
            id="settings-modal-title"
            className="text-base font-semibold text-slate-900"
          >
            应用偏好、签名与网络设置
          </h2>
          <button
            type="button"
            onClick={onClose}
            disabled={saving}
            aria-label="关闭设置"
            className="cursor-pointer rounded-md p-1.5 text-slate-500 transition hover:bg-slate-100 hover:text-slate-800"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="max-h-[70vh] min-h-0 space-y-5 overflow-y-auto px-5 py-4">
          {/* 阅读隐私设置 */}
          <section className="space-y-2 rounded-lg border border-slate-200 bg-slate-50/70 p-3.5">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2 text-sm font-semibold text-slate-800">
                <Image className="h-4 w-4 text-blue-600" />
                <span>默认自动显示邮件远程图片</span>
              </div>
              <label className="inline-flex cursor-pointer items-center gap-1.5 text-xs font-medium text-slate-700">
                <input
                  type="checkbox"
                  checked={remoteImagesDraft}
                  onChange={(e) => setRemoteImagesDraft(e.target.checked)}
                  className="h-4 w-4 accent-blue-600"
                />
                开启
              </label>
            </div>
            <p className="text-[11px] text-slate-500">
              关闭后将在阅读和回复引用中默认拦截外部追踪像素图片，并在需要时按单封手动点击显示。
            </p>
          </section>

          {/* 系统与提醒设置 */}
          <section className="space-y-2.5 rounded-lg border border-slate-200 bg-slate-50/70 p-3.5">
            <div className="flex items-center gap-2 text-sm font-semibold text-slate-800">
              <Bell className="h-4 w-4 text-blue-600" />
              <span>系统启动与新邮件提醒</span>
            </div>
            <div className="space-y-2 text-xs text-slate-700">
              <label className="flex cursor-pointer items-center justify-between">
                <span className="inline-flex items-center gap-1.5">
                  <Power className="h-3.5 w-3.5 text-slate-500" />
                  Windows 开机自动启动 聚邮
                </span>
                <input
                  type="checkbox"
                  checked={autostartDraft}
                  onChange={(e) => setAutostartDraft(e.target.checked)}
                  className="h-4 w-4 accent-blue-600"
                />
              </label>
              <label className="flex cursor-pointer items-center justify-between">
                <span>收到新邮件时弹出右下角桌面提醒弹窗</span>
                <input
                  type="checkbox"
                  checked={popupDraft}
                  onChange={(e) => setPopupDraft(e.target.checked)}
                  className="h-4 w-4 accent-blue-600"
                />
              </label>
              <label className="flex cursor-pointer items-center justify-between">
                <span>收到新邮件时播放提示音</span>
                <input
                  type="checkbox"
                  checked={soundDraft}
                  onChange={(e) => setSoundDraft(e.target.checked)}
                  className="h-4 w-4 accent-blue-600"
                />
              </label>
              <label className="flex items-center justify-between pt-1">
                <span>后台长连接检查频率（零重复登录防限流）</span>
                <select
                  value={syncIntervalDraft}
                  onChange={(e) => setSyncIntervalDraft(Number(e.target.value))}
                  className="rounded-md border border-slate-300 bg-white px-2 py-1 text-xs text-slate-700 outline-none focus:border-blue-600"
                >
                  <option value={15}>15 秒（极速）</option>
                  <option value={20}>20 秒（推荐均衡）</option>
                  <option value={30}>30 秒（多账号防限流）</option>
                  <option value={60}>60 秒（超低频省流）</option>
                </select>
              </label>
            </div>
          </section>

          {/* 邮件签名（支持全局默认与按账号区分） */}
          <section className="space-y-2 rounded-lg border border-slate-200 bg-slate-50/70 p-3.5">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2 text-sm font-semibold text-slate-800">
                <FileSignature className="h-4 w-4 text-blue-600" />
                <span>个人邮件签名</span>
              </div>
              <select
                value={signatureTarget}
                onChange={(e) => setSignatureTarget(e.target.value)}
                aria-label="选择配置签名的账号"
                className="max-w-48 truncate rounded-md border border-slate-300 bg-white px-2 py-1 text-xs text-slate-700 outline-none focus:border-blue-600"
              >
                <option value="__global__">全局默认签名</option>
                {accounts.map((acc) => (
                  <option key={acc.id} value={acc.id}>
                    {acc.displayName} ({acc.email})
                  </option>
                ))}
              </select>
            </div>
            <textarea
              rows={3}
              value={
                signatureTarget === "__global__"
                  ? signatureDraft
                  : (accountSigsDraft[signatureTarget] ?? "")
              }
              onChange={(e) => {
                const val = e.target.value;
                if (signatureTarget === "__global__") {
                  setSignatureDraft(val);
                } else {
                  setAccountSigsDraft((prev) => ({
                    ...prev,
                    [signatureTarget]: val,
                  }));
                }
              }}
              placeholder={
                signatureTarget === "__global__"
                  ? "例如：\n张三 | 产品经理\n电话：138-0000-0000"
                  : "留空则自动沿用「全局默认签名」；填写后该发件账号优先使用此专属签名"
              }
              className="w-full resize-none rounded-lg border border-slate-300 bg-white px-3 py-2 text-xs leading-relaxed text-slate-900 outline-none focus:border-blue-600"
            />
            <p className="text-[11px] text-slate-500">
              写新邮件、回复或转发时将自动按所选发件账号插入对应签名。
            </p>
          </section>

          {/* 本地磁盘缓存管理 */}
          <section className="flex items-center justify-between gap-3 rounded-lg border border-slate-200 bg-slate-50/70 p-3.5">
            <div className="space-y-0.5">
              <div className="flex items-center gap-2 text-sm font-semibold text-slate-800">
                <HardDrive className="h-4 w-4 text-blue-600" />
                <span>本地正文与附件缓存</span>
              </div>
              <p className="text-[11px] text-slate-500">
                {cacheStats
                  ? `当前占用 ${formatCacheSize(cacheStats.totalBytes)}（共 ${cacheStats.fileCount} 个文件）`
                  : "正在统计缓存体积..."}
              </p>
            </div>
            <button
              type="button"
              onClick={() => void handleClearCache()}
              disabled={clearingCache || !cacheStats || cacheStats.fileCount === 0}
              className="inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:border-rose-300 hover:bg-rose-50 hover:text-rose-700 disabled:cursor-not-allowed disabled:opacity-50"
            >
              {clearingCache ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Trash2 className="h-3.5 w-3.5" />
              )}
              一键清理缓存
            </button>
          </section>

          {/* 应用版本与自动更新 */}
          <section className="flex items-center justify-between gap-3 rounded-lg border border-slate-200 bg-slate-50/70 p-3.5">
            <div className="min-w-0">
              <div className="flex items-center gap-2 text-sm font-semibold text-slate-800">
                <RefreshCw className="h-4 w-4 text-blue-600" />
                <span>聚邮版本与自动更新</span>
                <span className="rounded bg-blue-50 px-1.5 py-0.5 font-mono text-[11px] font-medium text-blue-700">
                  v{appVersion}
                </span>
              </div>
              <p className="mt-0.5 text-[11px] text-slate-500">
                更新源：https://ff.dyxiu.cn（支持 Ed25519 签名校验与一键覆盖升级）
              </p>
            </div>
            <button
              type="button"
              onClick={() => void handleCheckUpdate()}
              disabled={checkingUpdate}
              className="inline-flex shrink-0 cursor-pointer items-center gap-1.5 rounded-lg border border-blue-200 bg-white px-3 py-1.5 text-xs font-medium text-blue-700 transition hover:bg-blue-50 disabled:opacity-50"
            >
              {checkingUpdate ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <RefreshCw className="h-3.5 w-3.5" />
              )}
              {checkingUpdate ? "检查中..." : "检查更新"}
            </button>
          </section>

          {/* 邮件翻译引擎设置 */}
          <section className="space-y-2.5 rounded-lg border border-slate-200 bg-slate-50/70 p-3.5">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2 text-sm font-semibold text-slate-800">
                <Languages className="h-4 w-4 text-blue-600" />
                <span>外文邮件翻译引擎</span>
              </div>
              <div className="inline-flex overflow-hidden rounded-md border border-slate-200 bg-white text-xs">
                <button
                  type="button"
                  onClick={() => setTranslateProvider("free")}
                  className={`cursor-pointer px-2.5 py-1 font-medium transition ${
                    translateProvider === "free"
                      ? "bg-blue-600 text-white"
                      : "text-slate-600 hover:bg-slate-50"
                  }`}
                >
                  免费免配置
                </button>
                <button
                  type="button"
                  onClick={() => setTranslateProvider("openai")}
                  className={`cursor-pointer border-l border-slate-200 px-2.5 py-1 font-medium transition ${
                    translateProvider === "openai"
                      ? "bg-blue-600 text-white"
                      : "text-slate-600 hover:bg-slate-50"
                  }`}
                >
                  自定义 AI / Ollama
                </button>
              </div>
            </div>
            {translateProvider === "free" ? (
              <p className="text-[11px] leading-relaxed text-slate-500">
                开箱即用，自动走本地代理（如已开启），支持保留原邮件 HTML 排版及「中文译文 / 双语对照 / 原文」一键切换，仅在手动点击翻译时才发送文本。
              </p>
            ) : (
              <div className="space-y-2 pt-1">
                <p className="text-[11px] leading-relaxed text-slate-500">
                  支持任意 OpenAI 兼容接口（DeepSeek、通义千问、OpenAI，或本机 Ollama 如 <code className="rounded bg-slate-200/70 px-1">http://127.0.0.1:11434/v1</code> 实现纯离线翻译）。API Key 加密存入系统凭据库。
                </p>
                <div className="grid grid-cols-2 gap-2">
                  <input
                    type="text"
                    value={translateApiBase}
                    onChange={(e) => setTranslateApiBase(e.target.value)}
                    placeholder="API Base URL（如 https://api.deepseek.com/v1）"
                    className="col-span-2 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs text-slate-900 outline-none focus:border-blue-600"
                  />
                  <input
                    type="text"
                    value={translateModel}
                    onChange={(e) => setTranslateModel(e.target.value)}
                    placeholder="模型名（如 deepseek-chat / qwen2.5:7b）"
                    className="rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs text-slate-900 outline-none focus:border-blue-600"
                  />
                  <input
                    type="password"
                    value={translateApiKey}
                    onChange={(e) => setTranslateApiKey(e.target.value)}
                    placeholder="API Key（本机 Ollama 可留空）"
                    className="rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs text-slate-900 outline-none focus:border-blue-600"
                  />
                </div>
              </div>
            )}
          </section>

          {/* 账号密码与配置导出 / 导入 */}
          <section className="space-y-2.5 rounded-lg border border-slate-200 bg-slate-50/70 p-3.5">
            <div className="flex items-center gap-2 text-sm font-semibold text-slate-800">
              <Shield className="h-4 w-4 text-blue-600" />
              <span>账号密码与配置备份（导出 / 导入）</span>
            </div>
            <p className="text-[11px] leading-relaxed text-slate-500">
              导出所有已接入邮箱的地址、授权码/OAuth 令牌、IMAP/SMTP 参数、代理与签名配置，方便换机或重装系统一键恢复。
            </p>
            <input
              type="password"
              value={backupPassword}
              onChange={(e) => setBackupPassword(e.target.value)}
              placeholder="备份加密密码（推荐填写，使用 AES-256-GCM 加密；留空则导出明文 JSON）"
              className="w-full rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs text-slate-900 outline-none focus:border-blue-600"
            />
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => void handleExportConfig()}
                disabled={exportingBackup || importingBackup}
                className="inline-flex flex-1 cursor-pointer items-center justify-center gap-1.5 rounded-lg border border-blue-200 bg-white px-3 py-1.5 text-xs font-medium text-blue-700 transition hover:bg-blue-50 disabled:opacity-50"
              >
                {exportingBackup ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Download className="h-3.5 w-3.5" />
                )}
                导出账号与配置
              </button>
              <button
                type="button"
                onClick={() => void handleImportConfig()}
                disabled={exportingBackup || importingBackup}
                className="inline-flex flex-1 cursor-pointer items-center justify-center gap-1.5 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-100 disabled:opacity-50"
              >
                {importingBackup ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Upload className="h-3.5 w-3.5" />
                )}
                从备份导入恢复
              </button>
            </div>
          </section>

          {/* 本地代理配置 */}
          <section className="space-y-2.5 rounded-lg border border-slate-200 bg-slate-50/70 p-3.5">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2 text-sm font-semibold text-slate-800">
                <Globe className="h-4 w-4 text-blue-600" />
                <span>本地网络代理（用于连接 Gmail / Outlook）</span>
              </div>
              <label className="inline-flex cursor-pointer items-center gap-1.5 text-xs font-medium text-slate-700">
                <input
                  type="checkbox"
                  checked={proxyEnabled}
                  onChange={(e) => setProxyEnabled(e.target.checked)}
                  className="h-4 w-4 accent-blue-600"
                />
                启用
              </label>
            </div>
            <div>
              <input
                type="text"
                value={proxyUrl}
                onChange={(e) => setProxyUrl(e.target.value)}
                disabled={!proxyEnabled}
                placeholder="http://127.0.0.1:7890 或 socks5://127.0.0.1:7891"
                className="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-xs text-slate-900 outline-none focus:border-blue-600 disabled:bg-slate-100 disabled:text-slate-400"
              />
              <p className="mt-1 text-[11px] text-slate-500">
                支持本地 HTTP 与 SOCKS5 代理；若本机已开 TUN 全局透明代理可保持关闭。
              </p>
            </div>
          </section>

          {/* OAuth2 客户端配置 */}
          <section className="space-y-3 rounded-lg border border-slate-200 bg-slate-50/70 p-3.5">
            <div className="flex items-center gap-2 text-sm font-semibold text-slate-800">
              <KeyRound className="h-4 w-4 text-blue-600" />
              <span>OAuth2 客户端凭据（Outlook / Gmail 浏览器授权）</span>
            </div>

            <div>
              <label
                htmlFor="ms-client-id"
                className="block text-xs font-medium text-slate-700"
              >
                Microsoft Outlook / Hotmail Client ID（Azure 应用 ID）
              </label>
              <input
                id="ms-client-id"
                type="text"
                value={msClientId}
                onChange={(e) => setMsClientId(e.target.value)}
                placeholder="例如：xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx"
                className="mt-1 w-full rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs outline-none focus:border-blue-600"
              />
              <p className="mt-1 text-[11px] text-slate-500">
                在 Azure Portal → 应用注册中免费创建「公共客户端/桌面」，添加重定向 URI：<code>http://localhost</code>，并勾选个人 Microsoft 账户支持。
              </p>
            </div>

            <div className="border-t border-slate-200/80 pt-3">
              <label
                htmlFor="google-client-id"
                className="block text-xs font-medium text-slate-700"
              >
                Google Gmail OAuth Client ID（选填，也可用应用专用密码直连）
              </label>
              <input
                id="google-client-id"
                type="text"
                value={googleClientId}
                onChange={(e) => setGoogleClientId(e.target.value)}
                placeholder="xxx.apps.googleusercontent.com"
                className="mt-1 w-full rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs outline-none focus:border-blue-600"
              />
              <input
                type="password"
                value={googleClientSecret}
                onChange={(e) => setGoogleClientSecret(e.target.value)}
                placeholder="Google Client Secret（桌面端凭据提供时填写）"
                className="mt-2 w-full rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs outline-none focus:border-blue-600"
              />
            </div>
          </section>
        </div>

        {(notice || errorMsg) && (
          <div
            role={errorMsg ? "alert" : "status"}
            className={`mx-5 mb-3 max-h-24 shrink-0 overflow-y-auto break-words rounded-lg border px-3 py-2 text-xs ${
              errorMsg
                ? "border-rose-200 bg-rose-50 text-rose-700"
                : "border-blue-200 bg-blue-50 text-blue-800"
            }`}
          >
            {notice && <p>{notice}</p>}
            {errorMsg && <p>{errorMsg}</p>}
          </div>
        )}

        <div className="flex items-center justify-end gap-2 border-t border-slate-100 px-5 py-3.5">
          <button
            type="button"
            onClick={onClose}
            disabled={saving}
            className="cursor-pointer rounded-lg px-3.5 py-2 text-sm font-medium text-slate-600 transition hover:bg-slate-100"
          >
            取消
          </button>
          <button
            type="submit"
            disabled={saving}
            className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-blue-600 px-4 py-2 text-sm font-medium text-white shadow-xs transition hover:bg-blue-700 disabled:opacity-60"
          >
            {saving ? (
              <Loader2 className="h-4 w-4 animate-spin" />
            ) : (
              <Save className="h-4 w-4" />
            )}
            保存设置
          </button>
        </div>
      </form>
    </div>
  );
}
