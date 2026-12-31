// What the form asks for each provider, apart from the browser sign-in (`oauth_fields.ts`),
// and how the answers become options of rclone.

import type { RemoteConfigData } from "./backend.ts";
import { selectInput, selectSaved, settingsRow, textInput, type Choices, type FormField } from "./form_fields.ts";

export type Fields = Record<string, string>;

/** The controls for some providers. Each provider keeps its values while another one is chosen. */
export interface FieldGroup {
  rows: HTMLElement[];
  handles(provider: string): boolean;
  /** Called for each choice of a provider. Shows the rows for it, or none. */
  show(provider: string): void;
  load(saved: RemoteConfigData): void;
  /** The options that have a control here. The form shows the other saved options as they are. */
  keys(provider: string): readonly string[];
  collect(provider: string, fields: Fields): void;
  /** The rows that the tutorial explains. */
  tutorialRows(provider: string): HTMLElement[];
}

export const PROVIDERS = [
  ["Google Drive / Photos", "drive", "Drive"],
  ["Google Photos / Drive (limited)", "gphotos", "Google Photos"],
  ["Dropbox", "dropbox", "Dropbox"],
  ["Microsoft OneDrive", "onedrive", "OneDrive"],
  ["Box", "box", "Box"],
  ["pCloud", "pcloud", "pCloud"],
  ["iCloud Drive / Photos", "iclouddrive", "iCloud"],
  ["Koofr", "koofr", "Koofr"],
  ["Proton Drive", "protondrive", "Proton Drive"],
  ["MEGA", "mega", "MEGA"],
  ["Nextcloud", "nextcloud", "Nextcloud"],
  ["S3-compatible storage", "s3", "S3"],
  ["WebDAV", "webdav", "WebDAV"],
  ["Other provider (rclone config)", "__external__", "Remote"],
] as const;

export const NAME_PLACEHOLDERS: Record<string, string> = {
  drive: "Personal Drive", gphotos: "Personal Photos", dropbox: "Personal Dropbox",
  onedrive: "Personal OneDrive", box: "Work Box", pcloud: "Personal pCloud",
  iclouddrive: "Personal iCloud", koofr: "Personal Koofr", protondrive: "Personal Proton Drive",
  mega: "Personal MEGA", nextcloud: "Personal Nextcloud", s3: "Archive S3", webdav: "Nextcloud",
};

export const setVisible = (rows: readonly HTMLElement[], visible: boolean): void => rows.forEach(row => { row.hidden = !visible; });

const KEEP_SAVED = "Leave blank to keep saved value";

interface AccountField {
  key: string;
  label: string;
  placeholder: string;
  choices?: Choices;
  secret?: boolean;
  /** Sent only if filled in, and not explained in the tutorial. */
  optional?: boolean;
}

const ACCOUNT_FIELDS: Record<string, readonly AccountField[]> = {
  iclouddrive: [
    { key: "service", label: "iCloud service", placeholder: "", choices: [["drive", "iCloud Drive"], ["photos", "iCloud Photos"]] },
    { key: "apple_id", label: "Apple ID", placeholder: "Apple ID" },
    { key: "password", label: "Password", placeholder: "Password", secret: true },
  ],
  mega: [
    { key: "user", label: "MEGA user", placeholder: "Email" },
    { key: "pass", label: "Password", placeholder: "Password", secret: true },
    { key: "2fa", label: "2FA code", placeholder: "Optional 2FA code", optional: true },
  ],
  protondrive: [
    { key: "username", label: "Proton user", placeholder: "Email" },
    { key: "password", label: "Password", placeholder: "Password", secret: true },
    { key: "2fa", label: "2FA code", placeholder: "Optional 2FA code", optional: true },
    { key: "mailbox_password", label: "Mailbox password", placeholder: "Mailbox password", secret: true, optional: true },
  ],
  koofr: [
    { key: "user", label: "Koofr user", placeholder: "Email" },
    { key: "password", label: "Password", placeholder: "Password", secret: true },
  ],
};
/** Options without a control that these providers need. */
const ACCOUNT_DEFAULTS: Record<string, Fields> = { protondrive: { enable_caching: "false" }, koofr: { provider: "koofr" } };

/** Providers that need only an account. */
export function accountGroups(): FieldGroup[] {
  return Object.entries(ACCOUNT_FIELDS).map(([provider, definitions]) => {
    const items = definitions.map(definition => {
      const control: FormField = definition.choices ? selectInput(definition.choices) : textInput(definition.placeholder, definition.secret ? "password" : "text");
      return { ...definition, control, row: settingsRow(definition.label, control) };
    });
    const handles = (chosen: string) => chosen === provider;
    // A saved 2FA code is shown with the other options.
    const saved = items.filter(({ key }) => key !== "2fa");
    return {
      handles,
      rows: items.map(({ row }) => row),
      show: chosen => setVisible(items.map(({ row }) => row), handles(chosen)),
      load({ fields }) {
        for (const { key, control, secret } of saved) {
          if (control instanceof HTMLSelectElement) { if (fields[key] !== undefined) selectSaved(control, fields[key]); }
          else control.value = fields[key] ?? "";
          if (secret && control instanceof HTMLInputElement) control.placeholder = KEEP_SAVED;
        }
      },
      keys: () => saved.map(({ key }) => key),
      collect(_, fields) {
        for (const [key, value] of Object.entries(ACCOUNT_DEFAULTS[provider] ?? {})) fields[key] ||= value;
        for (const { key, control, secret, optional } of items) {
          const value = secret ? control.value : control.value.trim();
          if (value || !optional) fields[key] = value;
        }
      },
      tutorialRows: () => items.filter(({ optional }) => !optional).map(({ row }) => row),
    };
  });
}

const S3_OPTIONS = [
  { label: "Cloudflare R2", provider: "Cloudflare", suffix: "Cloudflare R2", endpoint: "https://<ACCOUNT_ID>.r2.cloudflarestorage.com", region: "auto", extra: { acl: "private", no_check_bucket: "true" } },
  { label: "MinIO / S3-compatible", provider: "Minio", suffix: "MinIO", endpoint: "http://127.0.0.1:9000", region: "us-east-1", extra: {} },
  // rclone knows the addresses of Amazon.
  { label: "Amazon S3", provider: "AWS", suffix: "Amazon S3", endpoint: "", region: "us-east-1", extra: {} },
  { label: "Wasabi", provider: "Wasabi", suffix: "Wasabi", endpoint: "https://s3.wasabisys.com", region: "us-east-1", extra: {} },
  { label: "Other S3-compatible", provider: "Other", suffix: "S3", endpoint: "https://s3.example.com", region: "us-east-1", extra: {} },
] as const;

export interface S3Group extends FieldGroup { bucket(): string; suffix(): string }

export function s3Group(): S3Group {
  const service = selectInput(S3_OPTIONS.map(option => [option.provider, option.label]));
  const endpoint = textInput("Endpoint");
  const region = textInput("us-east-1");
  const accessKey = textInput("Access key");
  const secretKey = textInput("Secret key", "password");
  const bucket = textInput("Bucket name or bucket/folder");
  const endpointRow = settingsRow("Endpoint", endpoint);
  const [serviceRow, accessRow, secretRow, bucketRow] = [
    settingsRow("S3 provider", service), settingsRow("Access key", accessKey), settingsRow("Secret key", secretKey), settingsRow("Bucket", bucket),
  ];
  const rows = [serviceRow, endpointRow, settingsRow("Region", region), accessRow, secretRow, bucketRow];
  const option = () => S3_OPTIONS.find(item => item.provider === service.value) ?? S3_OPTIONS[0];
  /** Fills in the usual values of the service, unless the user has typed others. */
  const suggest = () => {
    const chosen = option();
    endpoint.placeholder = chosen.endpoint || "Optional";
    if (!endpoint.value || S3_OPTIONS.some(item => item.endpoint === endpoint.value)) endpoint.value = chosen.endpoint;
    region.placeholder = chosen.region;
    if (!region.value || S3_OPTIONS.some(item => item.region === region.value)) region.value = chosen.region;
    endpointRow.hidden = !chosen.endpoint;
  };
  service.addEventListener("change", () => {
    // Otherwise the address of the service before would be saved without being visible.
    if (!option().endpoint) endpoint.value = "";
    suggest();
  });
  const handles = (provider: string) => provider === "s3";
  return {
    handles, rows,
    show(provider) {
      setVisible(rows, handles(provider));
      if (handles(provider)) suggest();
    },
    load({ fields, remotePath }) {
      if (fields.provider !== undefined) selectSaved(service, fields.provider);
      endpoint.value = fields.endpoint ?? "";
      region.value = fields.region ?? "";
      accessKey.value = fields.access_key_id ?? "";
      secretKey.value = fields.secret_access_key ?? "";
      secretKey.placeholder = KEEP_SAVED;
      bucket.value = remotePath;
    },
    keys: () => ["provider", "endpoint", "region", "access_key_id", "secret_access_key"],
    collect(_, fields) {
      fields.provider = service.value;
      fields.access_key_id = accessKey.value.trim();
      fields.secret_access_key = secretKey.value;
      fields.region = region.value.trim();
      fields.endpoint = endpoint.value.trim();
    },
    tutorialRows: () => [serviceRow, accessRow, secretRow, bucketRow],
    bucket: () => bucket.value.trim().replace(/^\/+|\/+$/g, ""),
    suffix: () => option().suffix,
  };
}

/** Options that a new remote gets once. The user can change them later. */
export function newS3Options(provider: string): Fields {
  return { ...S3_OPTIONS.find(option => option.provider === provider)?.extra };
}

const WEBDAV_VENDORS = [
  { label: "Nextcloud", vendor: "nextcloud", suffix: "Nextcloud", url: "https://cloud.example.com/remote.php/dav/files/user" },
  { label: "ownCloud", vendor: "owncloud", suffix: "ownCloud", url: "https://cloud.example.com/remote.php/webdav/" },
  { label: "SharePoint Online", vendor: "sharepoint", suffix: "SharePoint WebDAV", url: "https://tenant.sharepoint.com/sites/site/Shared%20Documents" },
  { label: "SharePoint NTLM", vendor: "sharepoint-ntlm", suffix: "SharePoint NTLM", url: "https://sharepoint.example.com/sites/site/Documents" },
  { label: "Fastmail Files", vendor: "fastmail", suffix: "Fastmail Files", url: "https://webdav.fastmail.com/" },
  { label: "rclone WebDAV server", vendor: "rclone", suffix: "rclone WebDAV", url: "http://127.0.0.1:8080/" },
  { label: "Other WebDAV", vendor: "other", suffix: "WebDAV", url: "https://cloud.example.com/webdav" },
] as const;

/** `nextcloud` is not a provider of rclone. It is WebDAV with a shorter form. */
export const isNextcloud = (saved: RemoteConfigData): boolean => saved.provider === "webdav" && saved.fields.vendor === "nextcloud";

function nextcloudUrl(server: string, username: string): string {
  const address = server.trim().replace(/\/+$/, "");
  if (address.toLowerCase().includes("/remote.php/")) return `${address}/`;
  return `${address}/remote.php/dav/files/${encodeURIComponent(username.trim())}/`;
}

export interface WebdavGroup extends FieldGroup { suffix(): string }

export function webdavGroup(): WebdavGroup {
  const vendor = selectInput(WEBDAV_VENDORS.map(option => [option.vendor, option.label]));
  const url = textInput();
  const user = textInput("Username");
  const password = textInput("Password", "password");
  const vendorRow = settingsRow("WebDAV vendor", vendor);
  const urlRow = settingsRow("Server address", url);
  const signInRows = [urlRow, settingsRow("Username", user), settingsRow("Password", password)];
  const option = () => WEBDAV_VENDORS.find(item => item.vendor === vendor.value) ?? WEBDAV_VENDORS[0];
  const suggest = () => { url.placeholder = option().url; };
  vendor.addEventListener("change", suggest);
  const handles = (provider: string) => provider === "webdav" || provider === "nextcloud";
  return {
    handles,
    rows: [vendorRow, ...signInRows],
    show(provider) {
      setVisible(signInRows, handles(provider));
      vendorRow.hidden = provider !== "webdav";
      const nextcloud = provider === "nextcloud";
      urlRow.querySelector(".settings-label")!.textContent = nextcloud ? "Server address" : "WebDAV URL";
      if (nextcloud) url.placeholder = "https://cloud.example.com";
      else suggest();
    },
    load(saved) {
      const { fields } = saved;
      selectSaved(vendor, fields.vendor ?? "other");
      url.value = fields.url ?? "";
      if (isNextcloud(saved)) url.value = url.value.replace(/\/remote\.php\/(?:dav\/files\/[^/]+|webdav)\/?$/i, "");
      user.value = fields.user ?? "";
      password.value = fields.pass ?? "";
      password.placeholder = KEEP_SAVED;
    },
    keys: () => ["vendor", "url", "user", "pass"],
    collect(provider, fields) {
      const nextcloud = provider === "nextcloud";
      fields.url = nextcloud ? nextcloudUrl(url.value, user.value) : url.value.trim();
      fields.vendor = nextcloud ? "nextcloud" : vendor.value;
      fields.user = user.value.trim();
      if (password.value) fields.pass = password.value;
    },
    tutorialRows: provider => provider === "webdav" ? [vendorRow, ...signInRows] : signInRows,
    suffix: () => option().suffix,
  };
}
