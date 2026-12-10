import { useEffect, useRef, useState } from "react";
import {
  CheckCircle2,
  ExternalLink,
  Info,
  Loader2,
  Settings,
  ShieldCheck,
  X,
} from "lucide-react";
import {
  addAccount,
  addOAuthAccount,
  detectProvider,
  reauthorizeOAuthAccount,
  testAccountConnection,
  updateAccount,
  type Account,
  type AccountInput,
  type ProviderPreset,
} from "../api/client";

interface AddAccountModalProps {
  open: boolean;
  editingAccount?: Account | null;
  onClose: () => void;
  onAdded: (account: Account) => void;
  onUpdated?: (account: Account) => void;
  onOpenSettings: () => void;
}

export default function AddAccountModal({
  open,
  editingAccount = null,
  onClose,
  onAdded,
  onUpdated,
  onOpenSettings,
}: AddAccountModalProps) {
  const isEditing = Boolean(editingAccount);
  const [email, setEmail] = useState("");
  const [displayName, setDisplayName] = useState("");
  const [password, setPassword] = useState("");
  const [providerId, setProviderId] = useState("custom");
  const [imapHost, setImapHost] = useState("");
  const [imapPort, setImapPort] = useState(993);
  const [smtpHost, setSmtpHost] = useState("");
  const [smtpPort, setSmtpPort] = useState(465);
  const [preset, setPreset] = useState<ProviderPreset | null>(null);
  const [authMode, setAuthMode] = useState<"password" | "oauth2">("password");
  const [showAdvanced, setShowAdvanced] = useState(false);

  const [testing, setTesting] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [reauthorizing, setReauthorizing] = useState(false);
  const [detecting, setDetecting] = useState(false);
  const [testSuccess, setTestSuccess] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const detectSeqRef = useRef(0);

  useEffect(() => {
    if (!open) return;
    setErrorMsg(null);
    setTestSuccess(null);
    if (editingAccount) {
      setEmail(editingAccount.email);
      setDisplayName(editingAccount.displayName);
      setPassword("");
      setProviderId(editingAccount.providerId);
      setImapHost(editingAccount.imapHost);
      setImapPort(editingAccount.imapPort);
      setSmtpHost(editingAccount.smtpHost);
      setSmtpPort(editingAccount.smtpPort);
      setAuthMode(editingAccount.authType === "oauth2" ? "oauth2" : "password");
      setPreset(null);
      setShowAdvanced(true);
    } else {
      setEmail("");
      setDisplayName("");
      setPassword("");
      setProviderId("custom");
      setImapHost("");
      setImapPort(993);
      setSmtpHost("");
      setSmtpPort(465);
      setAuthMode("password");
      setPreset(null);
      setShowAdvanced(false);
    }
  }, [open, editingAccount]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !submitting) onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, submitting, onClose]);

  useEffect(() => {
    if (isEditing) return;
    const seq = ++detectSeqRef.current;
    if (!email.includes("@")) {
      setDetecting(false);
      setPreset(null);
      setAuthMode("password");
      return;
    }
    // 邮箱地址变化时立即使旧识别结果失效，识别完成前禁止测试和提交
    setDetecting(true);
    const timer = setTimeout(() => {
      void detectProvider(email)
        .then((matched) => {
          if (seq !== detectSeqRef.current) return;
          setPreset(matched);
          if (matched) {
            setProviderId(matched.id);
            setImapHost(matched.imapHost);
            setImapPort(matched.imapPort);
            setSmtpHost(matched.smtpHost);
            setSmtpPort(matched.smtpPort);
            if (matched.oauthOnly) {
              setAuthMode("oauth2");
            } else if (!matched.supportsOauth2) {
              setAuthMode("password");
            }
          } else {
            // 切换到未知自定义域名时必须清空旧服务商主机，防止把新邮箱凭据发往旧服务器
            setProviderId("custom");
            setAuthMode("password");
            setImapHost("");
            setSmtpHost("");
            setImapPort(993);
            setSmtpPort(465);
            setShowAdvanced(true);
          }
        })
        .finally(() => {
          if (seq === detectSeqRef.current) {
            setDetecting(false);
          }
        });
    }, 150);
    return () => clearTimeout(timer);
  }, [email, isEditing]);

  if (!open) return null;

  const buildInput = (): AccountInput => ({
    email: email.trim(),
    displayName: displayName.trim() || email.trim(),
    providerId,
    imapHost: imapHost.trim(),
    imapPort: Number(imapPort) || 993,
    smtpHost: smtpHost.trim(),
    smtpPort: Number(smtpPort) || 465,
    useSsl: true,
    password,
  });

  const handleTest = async () => {
    setErrorMsg(null);
    setTestSuccess(null);
    if (!email.trim() || !imapHost.trim() || !password) {
      setErrorMsg("请先填写邮箱地址、IMAP 服务器和授权码。");
      return;
    }
    setTesting(true);
    try {
      const msg = await testAccountConnection(buildInput());
      setTestSuccess(msg);
    } catch (err) {
      setErrorMsg(String(err));
    } finally {
      setTesting(false);
    }
  };

  const handleReauthorizeOAuth = async () => {
    if (!editingAccount) return;
    setErrorMsg(null);
    setTestSuccess(null);
    setReauthorizing(true);
    try {
      const msg = await reauthorizeOAuthAccount(editingAccount.id);
      setTestSuccess(msg);
    } catch (err) {
      setErrorMsg(String(err));
    } finally {
      setReauthorizing(false);
    }
  };

  const handleOAuthLogin = async () => {
    setErrorMsg(null);
    setTestSuccess(null);
    if (!email.trim()) {
      setErrorMsg("请先输入你的 Gmail 或 Outlook 邮箱地址。");
      return;
    }
    setSubmitting(true);
    try {
      const account = await addOAuthAccount({
        email: email.trim(),
        displayName: displayName.trim() || email.trim(),
        providerId,
      });
      setEmail("");
      setDisplayName("");
      setPassword("");
      setPreset(null);
      onAdded(account);
      onClose();
    } catch (err) {
      setErrorMsg(String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setErrorMsg(null);
    setTestSuccess(null);

    if (isEditing && editingAccount) {
      if (!imapHost.trim() || !smtpHost.trim()) {
        setErrorMsg("请填写完整的 IMAP 和 SMTP 服务器地址。");
        return;
      }
      setSubmitting(true);
      try {
        const updated = await updateAccount({
          accountId: editingAccount.id,
          displayName: displayName.trim() || editingAccount.email,
          imapHost: imapHost.trim(),
          imapPort: Number(imapPort) || 993,
          smtpHost: smtpHost.trim(),
          smtpPort: Number(smtpPort) || 465,
          useSsl: true,
          password: password.trim() ? password.trim() : null,
        });
        onUpdated?.(updated);
        onClose();
      } catch (err) {
        setErrorMsg(String(err));
      } finally {
        setSubmitting(false);
      }
      return;
    }

    if (authMode === "oauth2") {
      await handleOAuthLogin();
      return;
    }
    if (!email.trim() || !imapHost.trim() || !smtpHost.trim() || !password) {
      setErrorMsg("请先填写完整的邮箱地址、IMAP/SMTP 服务器信息与授权码。");
      return;
    }
    setSubmitting(true);
    try {
      const account = await addAccount(buildInput());
      setEmail("");
      setDisplayName("");
      setPassword("");
      setPreset(null);
      onAdded(account);
      onClose();
    } catch (err) {
      setErrorMsg(String(err));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4 backdrop-blur-[1px]"
      role="dialog"
      aria-modal="true"
      aria-labelledby="add-account-title"
    >
      <div className="w-full max-w-lg rounded-xl border border-slate-200 bg-white shadow-xl">
        <div className="flex items-center justify-between border-b border-slate-100 px-5 py-4">
          <h2
            id="add-account-title"
            className="text-base font-semibold text-slate-900"
          >
            {isEditing ? "编辑邮箱账号配置" : "添加邮箱账号"}
          </h2>
          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={onOpenSettings}
              title="配置本地代理与 OAuth2 Client ID"
              className="inline-flex cursor-pointer items-center gap-1 rounded-md px-2 py-1 text-xs font-medium text-slate-600 transition hover:bg-slate-100 hover:text-blue-600"
            >
              <Settings className="h-3.5 w-3.5" />
              代理/OAuth设置
            </button>
            <button
              type="button"
              onClick={onClose}
              disabled={submitting}
              aria-label="关闭弹窗"
              className="cursor-pointer rounded-md p-1.5 text-slate-500 transition hover:bg-slate-100 hover:text-slate-800 focus-visible:outline-2 focus-visible:outline-blue-600"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        <form onSubmit={handleSubmit} className="space-y-4 px-5 py-4">
          <div>
            <label
              htmlFor="acc-email"
              className="block text-sm font-medium text-slate-700"
            >
              邮箱地址
            </label>
            <input
              id="acc-email"
              type="email"
              required
              autoFocus={!isEditing}
              disabled={isEditing}
              value={email}
              onChange={(e) => setEmail(e.target.value)}
              placeholder="支持 QQ / 163 / 126 / Gmail / Outlook / iCloud / Yahoo"
              className="mt-1.5 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm text-slate-900 outline-none transition focus:border-blue-600 focus:ring-2 focus:ring-blue-100 disabled:bg-slate-100 disabled:text-slate-500"
            />
          </div>

          {preset && (
            <div className="flex items-start gap-2.5 rounded-lg border border-blue-200 bg-blue-50/70 p-3 text-xs text-slate-700">
              <Info className="mt-0.5 h-4 w-4 shrink-0 text-blue-600" />
              <div className="space-y-0.5">
                <div className="font-semibold text-blue-900">
                  已自动匹配：{preset.name}（{preset.imapHost}:{preset.imapPort}）
                </div>
                <p className="leading-relaxed text-slate-600">
                  {preset.authHint}
                </p>
              </div>
            </div>
          )}

          {/* 支持双认证的海外邮箱（如 Gmail）提供模式切换 */}
          {preset?.supportsOauth2 && !preset.oauthOnly && (
            <div className="grid grid-cols-2 gap-1.5 rounded-lg bg-slate-100 p-1 text-xs font-medium">
              <button
                type="button"
                onClick={() => setAuthMode("password")}
                className={`cursor-pointer rounded-md py-1.5 transition ${
                  authMode === "password"
                    ? "bg-white text-slate-900 shadow-xs"
                    : "text-slate-600 hover:text-slate-900"
                }`}
              >
                应用专用密码（免配置）
              </button>
              <button
                type="button"
                onClick={() => setAuthMode("oauth2")}
                className={`cursor-pointer rounded-md py-1.5 transition ${
                  authMode === "oauth2"
                    ? "bg-white text-blue-700 shadow-xs"
                    : "text-slate-600 hover:text-slate-900"
                }`}
              >
                浏览器 OAuth2 授权
              </button>
            </div>
          )}

          {authMode === "password" ? (
            <div>
              <label
                htmlFor="acc-password"
                className="block text-sm font-medium text-slate-700"
              >
                {isEditing ? "新授权码 / 应用专用密码（留空则保持不变）" : "授权码 / 应用专用密码"}
              </label>
              <input
                id="acc-password"
                type="password"
                required={!isEditing}
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                placeholder={
                  isEditing
                    ? "若无需更换授权码请留空；粘贴新授权码后将自动校验连接"
                    : "请粘贴邮箱 IMAP 授权码或应用专用密码"
                }
                className="mt-1.5 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm text-slate-900 outline-none transition focus:border-blue-600 focus:ring-2 focus:ring-blue-100"
              />
              <p className="mt-1 flex items-center gap-1 text-xs text-slate-500">
                <ShieldCheck className="h-3.5 w-3.5 text-emerald-600" />
                凭据将加密存入 Windows 系统凭据管理器，绝不明文写入数据库。
              </p>
            </div>
          ) : (
            <div className="rounded-lg border border-slate-200 bg-slate-50 p-3 text-xs text-slate-600 space-y-2">
              <div className="font-medium text-slate-800">
                OAuth2 现代安全授权模式
              </div>
              {isEditing ? (
                <>
                  <p>
                    当前账号使用 OAuth2 令牌登录。若令牌已过期或被撤销，可点击下方按钮原地重新授权，保留全部本地邮件与缓存。
                  </p>
                  <button
                    type="button"
                    onClick={() => void handleReauthorizeOAuth()}
                    disabled={reauthorizing || submitting}
                    className="inline-flex cursor-pointer items-center gap-1.5 rounded-md border border-blue-200 bg-white px-3 py-1.5 text-xs font-medium text-blue-700 transition hover:bg-blue-50 disabled:opacity-60"
                  >
                    {reauthorizing ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <ExternalLink className="h-3.5 w-3.5" />
                    )}
                    {reauthorizing ? "等待浏览器重新授权..." : "浏览器原地重新授权"}
                  </button>
                </>
              ) : (
                <>
                  <p>
                    点击下方按钮将拉起系统浏览器完成 {preset?.name ?? "海外邮箱"} 登录授权，令牌自动加密保存并在过期前静默刷新。
                  </p>
                  <p className="text-slate-500">
                    若尚未填写 Client ID 或需要代理访问，请先点击右上角「代理/OAuth设置」。
                  </p>
                </>
              )}
            </div>
          )}

          <div>
            <label
              htmlFor="acc-name"
              className="block text-sm font-medium text-slate-700"
            >
              账号显示名称（选填）
            </label>
            <input
              id="acc-name"
              type="text"
              value={displayName}
              onChange={(e) => setDisplayName(e.target.value)}
              placeholder="例如：个人 Gmail / 工作 Outlook"
              className="mt-1.5 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm text-slate-900 outline-none transition focus:border-blue-600 focus:ring-2 focus:ring-blue-100"
            />
          </div>

          {(authMode === "password" || isEditing) && (
            <div>
              <button
                type="button"
                onClick={() => setShowAdvanced((v) => !v)}
                className="cursor-pointer text-xs font-medium text-blue-600 hover:text-blue-700 focus-visible:outline-2 focus-visible:outline-blue-600"
              >
                {showAdvanced
                  ? "收起服务器高级配置"
                  : "展开/自定义 IMAP & SMTP 服务器"}
              </button>

              {showAdvanced && (
                <div className="mt-2.5 grid grid-cols-3 gap-2.5 rounded-lg border border-slate-200 bg-slate-50 p-3">
                  <div className="col-span-2">
                    <label
                      htmlFor="imap-host"
                      className="block text-xs font-medium text-slate-600"
                    >
                      IMAP 服务器
                    </label>
                    <input
                      id="imap-host"
                      type="text"
                      value={imapHost}
                      onChange={(e) => setImapHost(e.target.value)}
                      placeholder="imap.example.com"
                      className="mt-1 w-full rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-xs"
                    />
                  </div>
                  <div>
                    <label
                      htmlFor="imap-port"
                      className="block text-xs font-medium text-slate-600"
                    >
                      IMAP 端口
                    </label>
                    <input
                      id="imap-port"
                      type="number"
                      value={imapPort}
                      onChange={(e) => setImapPort(Number(e.target.value))}
                      className="mt-1 w-full rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-xs"
                    />
                  </div>
                  <div className="col-span-2">
                    <label
                      htmlFor="smtp-host"
                      className="block text-xs font-medium text-slate-600"
                    >
                      SMTP 服务器
                    </label>
                    <input
                      id="smtp-host"
                      type="text"
                      value={smtpHost}
                      onChange={(e) => setSmtpHost(e.target.value)}
                      placeholder="smtp.example.com"
                      className="mt-1 w-full rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-xs"
                    />
                  </div>
                  <div>
                    <label
                      htmlFor="smtp-port"
                      className="block text-xs font-medium text-slate-600"
                    >
                      SMTP 端口
                    </label>
                    <input
                      id="smtp-port"
                      type="number"
                      value={smtpPort}
                      onChange={(e) => setSmtpPort(Number(e.target.value))}
                      className="mt-1 w-full rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-xs"
                    />
                  </div>
                </div>
              )}
            </div>
          )}

          {testSuccess && (
            <div className="flex items-center gap-2 rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 text-xs text-emerald-800">
              <CheckCircle2 className="h-4 w-4 shrink-0 text-emerald-600" />
              <span>{testSuccess}</span>
            </div>
          )}

          {errorMsg && (
            <div
              role="alert"
              className="rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs leading-relaxed text-rose-700"
            >
              {errorMsg}
            </div>
          )}

          <div className="flex items-center justify-between border-t border-slate-100 pt-3">
            {authMode === "password" ? (
              <button
                type="button"
                onClick={() => void handleTest()}
                disabled={testing || submitting || detecting}
                className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-3.5 py-2 text-sm font-medium text-slate-700 transition hover:bg-slate-50 disabled:cursor-not-allowed disabled:opacity-60"
              >
                {testing && <Loader2 className="h-4 w-4 animate-spin" />}
                测试连接
              </button>
            ) : (
              <span className="text-xs text-slate-400">
                将在系统浏览器中打开登录页
              </span>
            )}

            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={onClose}
                disabled={submitting}
                className="cursor-pointer rounded-lg px-3.5 py-2 text-sm font-medium text-slate-600 transition hover:bg-slate-100 disabled:opacity-60"
              >
                取消
              </button>
              <button
                type="submit"
                disabled={submitting || testing || detecting}
                className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-blue-600 px-4 py-2 text-sm font-medium text-white shadow-xs transition hover:bg-blue-700 disabled:cursor-not-allowed disabled:opacity-60"
              >
                {submitting ? (
                  <Loader2 className="h-4 w-4 animate-spin" />
                ) : authMode === "oauth2" ? (
                  <ExternalLink className="h-4 w-4" />
                ) : null}
                {submitting
                  ? isEditing
                    ? "正在校验并保存..."
                    : authMode === "oauth2"
                      ? "等待浏览器授权..."
                      : "连接并同步中..."
                  : isEditing
                    ? "保存修改"
                    : authMode === "oauth2"
                      ? "浏览器 OAuth2 登录"
                      : "添加并同步"}
              </button>
            </div>
          </div>
        </form>
      </div>
    </div>
  );
}
