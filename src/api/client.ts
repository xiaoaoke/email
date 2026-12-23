import { save as saveFileDialog } from "@tauri-apps/plugin-dialog";
import { invoke } from "@tauri-apps/api/core";

export interface HealthStatus {
  status: string;
  version: string;
  dbPath: string;
  accountCount: number;
}

export interface ProviderPreset {
  id: string;
  name: string;
  domains: string[];
  imapHost: string;
  imapPort: number;
  smtpHost: string;
  smtpPort: number;
  useSsl: boolean;
  requiresImapId: boolean;
  supportsOauth2: boolean;
  oauthOnly: boolean;
  authHint: string;
}

export interface Account {
  id: string;
  email: string;
  displayName: string;
  providerId: string;
  authType: string;
  imapHost: string;
  imapPort: number;
  smtpHost: string;
  smtpPort: number;
  useSsl: boolean;
  sortOrder: number;
  createdAt: number;
}

export interface AccountInput {
  email: string;
  displayName: string;
  providerId: string;
  imapHost: string;
  imapPort: number;
  smtpHost: string;
  smtpPort: number;
  useSsl: boolean;
  password: string;
}

export interface Folder {
  id: number;
  accountId: string;
  name: string;
  remoteName: string;
  role: string;
  uidValidity: number;
  lastSyncedUid: number;
  unreadCount: number;
}

export interface MessageSummary {
  id: number;
  accountId: string;
  accountEmail: string;
  folderId: number;
  uid: number;
  subject: string;
  fromName: string;
  fromAddr: string;
  dateTs: number;
  snippet: string;
  isSeen: boolean;
  isFlagged: boolean;
  hasAttachments: boolean;
  bodyFetched: boolean;
}

export interface AttachmentRecord {
  id: number;
  messageId: number;
  partId: string | null;
  filename: string;
  contentType: string;
  contentId: string | null;
  size: number;
  savedPath: string | null;
  isDownloaded: boolean;
}

export interface MessageDetail {
  id: number;
  accountId: string;
  folderId: number;
  uid: number;
  messageId: string | null;
  references?: string[];
  subject: string;
  fromName: string;
  fromAddr: string;
  replyTo: string | null;
  to: string[];
  cc: string[];
  dateTs: number;
  isSeen: boolean;
  isFlagged: boolean;
  textPlain: string | null;
  textHtml: string | null;
  attachments: AttachmentRecord[];
}

export interface SyncSummary {
  syncedFolders: number;
  newMessages: number;
  errors: string[];
}

export interface AttachmentListItem {
  id: number;
  messageId: number;
  filename: string;
  contentType: string;
  size: number;
  savedPath: string | null;
  subject: string;
  fromName: string;
  dateTs: number;
  accountEmail: string;
}

export interface ThreadItem {
  id: number;
  subject: string;
  fromName: string;
  fromAddr: string;
  dateTs: number;
  snippet: string;
  isSeen: boolean;
}

export interface SendEmailInput {
  accountId: string;
  to: string[];
  cc: string[];
  bcc: string[];
  subject: string;
  textPlain: string;
  textHtml: string | null;
  inReplyTo: string | null;
  references: string | null;
  attachmentPaths: string[];
}

export interface UpdateAccountInput {
  accountId: string;
  displayName: string;
  imapHost: string;
  imapPort: number;
  smtpHost: string;
  smtpPort: number;
  useSsl: boolean;
  password?: string | null;
}

export interface LocalDraft {
  id: string;
  accountId: string;
  mode: string;
  toText: string;
  ccText: string;
  bccText: string;
  subject: string;
  bodyHtml: string;
  bodyPlain: string;
  attachments: string[];
  quotedHtml: string | null;
  quotedPlain: string | null;
  quotedMetaJson: string | null;
  inReplyTo: string | null;
  referencesHeader: string | null;
  updatedAt: number;
}

export interface SaveDraftInput {
  id?: string | null;
  accountId: string;
  mode: string;
  toText: string;
  ccText: string;
  bccText: string;
  subject: string;
  bodyHtml: string;
  bodyPlain: string;
  attachments: string[];
  quotedHtml?: string | null;
  quotedPlain?: string | null;
  quotedMetaJson?: string | null;
  inReplyTo?: string | null;
  referencesHeader?: string | null;
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export const healthCheck = () => invoke<HealthStatus>("health_check");
export const detectProvider = (email: string) =>
  invoke<ProviderPreset | null>("detect_provider", { email });
export const listProviders = () => invoke<ProviderPreset[]>("list_providers");

export interface NetworkOAuthSettings {
  proxy: {
    enabled: boolean;
    url: string;
  };
  oauth: {
    googleClientId: string;
    googleClientSecret: string;
    microsoftClientId: string;
  };
}

export interface OAuthAccountInput {
  email: string;
  displayName: string;
  providerId: string;
}

export const testAccountConnection = (input: AccountInput) =>
  invoke<string>("test_account_connection", { input });
export const addAccount = (input: AccountInput) =>
  invoke<Account>("add_account", { input });
export const addOAuthAccount = (input: OAuthAccountInput) =>
  invoke<Account>("add_oauth_account", { input });
export const getNetworkOAuthSettings = () =>
  invoke<NetworkOAuthSettings>("get_network_oauth_settings");
export const saveNetworkOAuthSettings = (settings: NetworkOAuthSettings) =>
  invoke<void>("save_network_oauth_settings", { settings });
export const listAccounts = () => invoke<Account[]>("list_accounts");
export const renameAccount = (accountId: string, displayName: string) =>
  invoke<void>("rename_account", { accountId, displayName });
export const updateAccount = (input: UpdateAccountInput) =>
  invoke<Account>("update_account", { input });
export const reorderAccounts = (accountIds: string[]) =>
  invoke<void>("reorder_accounts", { accountIds });
export const deleteAccount = (accountId: string) =>
  invoke<void>("delete_account", { accountId });

export const listFolders = (accountId?: string) =>
  invoke<Folder[]>("list_folders", { accountId: accountId ?? null });

export const syncAccount = (accountId?: string, folderId?: number) =>
  invoke<SyncSummary>("sync_account", {
    accountId: accountId ?? null,
    folderId: folderId ?? null,
  });

export const loadOlderMessages = (folderId: number, limit?: number) =>
  invoke<number>("load_older_messages", {
    folderId,
    limit: limit ?? 50,
  });

export const listMessages = (params: {
  scope: "all_inboxes" | "flagged" | "folder" | "account_inbox";
  accountId?: string;
  folderId?: number;
  limit?: number;
  offset?: number;
}) =>
  invoke<MessageSummary[]>("list_messages", {
    scope: params.scope,
    accountId: params.accountId ?? null,
    folderId: params.folderId ?? null,
    limit: params.limit ?? 200,
    offset: params.offset ?? 0,
  });

export const getMessageDetail = (messageId: number) =>
  invoke<MessageDetail>("get_message_detail", { messageId });

export const setMessageSeen = (messageId: number, isSeen: boolean) =>
  invoke<void>("set_message_seen", { messageId, isSeen });

export const setMessageFlagged = (messageId: number, isFlagged: boolean) =>
  invoke<void>("set_message_flagged", { messageId, isFlagged });

export const sendEmail = (input: SendEmailInput) =>
  invoke<string>("send_email", { input });

export const deleteMessage = (messageId: number, allowPermanent = false) =>
  invoke<void>("delete_message", { messageId, allowPermanent });

export const moveMessage = (messageId: number, targetFolderId: number) =>
  invoke<void>("move_message", { messageId, targetFolderId });

export const batchSetSeen = (messageIds: number[], isSeen: boolean) =>
  invoke<number>("batch_set_seen", { messageIds, isSeen });

export const markAllSeen = (params: {
  scope: "unified_inbox" | "starred" | "folder" | "account_inbox";
  accountId?: string;
  folderId?: number;
}) =>
  invoke<number>("mark_all_seen", {
    scope: params.scope,
    accountId: params.accountId ?? null,
    folderId: params.folderId ?? null,
  });

export const batchDeleteMessages = (
  messageIds: number[],
  allowPermanent = false
) => invoke<number>("batch_delete_messages", { messageIds, allowPermanent });

export const batchMoveMessages = (
  messageIds: number[],
  targetFolderId: number
) => invoke<number>("batch_move_messages", { messageIds, targetFolderId });

export interface ContactSuggestion {
  name: string;
  email: string;
  count: number;
}

export interface CacheStats {
  totalBytes: number;
  fileCount: number;
  remainingBytes?: number;
  remainingFileCount?: number;
  protectedFileCount?: number;
}

export interface AppPreferences {
  autostart: boolean;
  notifyPopupEnabled: boolean;
  syncIntervalSecs: number;
}

export const saveDraft = (input: SaveDraftInput) =>
  invoke<LocalDraft>("save_draft", { input });

export const listDrafts = () => invoke<LocalDraft[]>("list_drafts");

export const deleteDraft = (draftId: string) =>
  invoke<void>("delete_draft", { draftId });

export const reauthorizeOAuthAccount = (accountId: string) =>
  invoke<string>("reauthorize_oauth_account", { accountId });

export const listContacts = (query?: string, limit = 12) =>
  invoke<ContactSuggestion[]>("list_contacts", {
    query: query ?? null,
    limit,
  });

export const getCacheStats = () => invoke<CacheStats>("get_cache_stats");

export const clearLocalCache = () => invoke<CacheStats>("clear_local_cache");

export const getAppPreferences = () =>
  invoke<AppPreferences>("get_app_preferences");

export const saveAppPreferences = (prefs: AppPreferences) =>
  invoke<void>("save_app_preferences", { prefs });

export interface ExportedAccountItem {
  email: string;
  displayName: string;
  providerId: string;
  authType: string;
  imapHost: string;
  imapPort: number;
  smtpHost: string;
  smtpPort: number;
  useSsl: boolean;
  credential: string;
  missingCredential?: boolean;
}

export interface ExportedConfigBundle {
  version: string;
  exportedAt: number;
  accounts: ExportedAccountItem[];
  proxy?: NetworkOAuthSettings["proxy"];
  oauth?: NetworkOAuthSettings["oauth"];
  missingCredentialEmails?: string[];
}

export interface ImportConfigSummary {
  importedCount: number;
  skippedCount: number;
  needReauthEmails: string[];
  proxyUpdated: boolean;
  oauthUpdated: boolean;
}

export const exportConfigBundle = () =>
  invoke<ExportedConfigBundle>("export_config_bundle");

export const importConfigBundle = (bundle: ExportedConfigBundle) =>
  invoke<ImportConfigSummary>("import_config_bundle", { bundle });

export const writeBackupFile = (date: string, content: string) =>
  invoke<string | null>("write_backup_file", { date, content });

export const readBackupFile = () =>
  invoke<string | null>("read_backup_file");

export async function openAttachment(attachmentId: number, notify: (msg: string) => void) {
  try {
    await invoke<void>("open_attachment", { attachmentId });
  } catch (err) {
    notify("打开附件失败：" + String(err));
  }
}

export async function saveAttachmentAs(
  attachment: Pick<AttachmentRecord, "id" | "filename">,
  notify: (msg: string) => void
) {
  try {
    const destinationPath = await saveFileDialog({ defaultPath: attachment.filename });
    if (!destinationPath) return;
    await invoke<void>("save_attachment_as", { attachmentId: attachment.id, destinationPath });
    notify("附件已保存到：" + destinationPath);
  } catch (err) {
    notify("保存附件失败：" + String(err));
  }
}

export const searchMessages = (
  query: string,
  accountId?: string,
  limit?: number
) =>
  invoke<MessageSummary[]>("search_messages", {
    query,
    accountId: accountId ?? null,
    limit: limit ?? 100,
  });

export const listThreadMessages = (messageId: number) =>
  invoke<ThreadItem[]>("list_thread_messages", { messageId });

export const listAllAttachments = (limit?: number) =>
  invoke<AttachmentListItem[]>("list_all_attachments", {
    limit: limit ?? 200,
  });

export interface TranslationSettings {
  provider: "free" | "openai";
  apiBaseUrl: string;
  apiKey: string;
  model: string;
  targetLang: string;
}

export interface TranslateMessageResult {
  translations: string[];
  fromCache: boolean;
  engineLabel: string;
}

export const getTranslationSettings = () =>
  invoke<TranslationSettings>("get_translation_settings");

export const saveTranslationSettings = (settings: TranslationSettings) =>
  invoke<void>("save_translation_settings", { settings });

export const translateMessageTexts = (
  messageId: number,
  texts: string[],
  forceRefresh = false
) =>
  invoke<TranslateMessageResult>("translate_message_texts", {
    messageId,
    texts,
    forceRefresh,
  });
