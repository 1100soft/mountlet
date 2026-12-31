// The part of the form for providers with a sign-in in the browser: which OAuth client is
// used, how the user signs in, and the options of Google Drive and Photos.

import { oauthPortStatus, openExternal, terminateOauthRclone, type DriveOauthSource, type RemoteConfigData } from "./backend.ts";
import { element } from "./dom.ts";
import { checkbox, checkRow, radioPair, selectInput, selectSaved, settingsRow, textButton, textInput } from "./form_fields.ts";
import { setVisible, type FieldGroup } from "./provider_fields.ts";
import { defaultOAuthClient, googleAccountValue, OAUTH_CLIENT_OPTIONS, OAUTH_REMOTE_TYPES, updateOAuthClientOptions } from "./remote_auth.ts";

export interface OauthGroup extends FieldGroup {
  /** The chosen client: `mountlet`, `rclone`, `custom`, or `reuse:<remote ID>`. */
  client: HTMLSelectElement;
  signInHere(): boolean;
  googleAccount(): string;
  checkPort(): Promise<void>;
}

const isGoogle = (provider: string) => provider === "drive" || provider === "gphotos";

function linkButton(label: string, url: string): HTMLButtonElement {
  return textButton(label, () => void openExternal(url), "link-button");
}

/** The sign-in answers on this port, so nothing else may use it. */
function portRow(): { row: HTMLElement; check: () => Promise<void> } {
  const row = element("div", "add-remote-port");
  const text = element("p", "add-remote-status");
  const stop = textButton("Stop leftover rclone", () => void terminateOauthRclone().then(check));
  const check = async () => {
    const { available, rclonePid, owner } = await oauthPortStatus();
    stop.hidden = available || !rclonePid;
    if (available) text.textContent = "OAuth port 53682 is available.";
    else if (rclonePid) text.textContent = "A leftover rclone process is using OAuth port 53682.";
    else text.textContent = owner ? `OAuth port 53682 is in use: ${owner}` : "OAuth port 53682 is in use by another program.";
  };
  row.append(text, stop);
  return { row, check };
}

export function oauthGroup(sources: readonly DriveOauthSource[], availability: Record<string, boolean>, saved?: RemoteConfigData): OauthGroup {
  const client = selectInput([
    ...OAUTH_CLIENT_OPTIONS,
    ...sources.filter(source => source.remoteId !== saved?.id).map(source => [`reuse:${source.remoteId}`, `Use ${source.label} credentials`] as const),
  ]);
  const clientId = textInput("Client ID");
  clientId.title = "OAuth client ID. This overrides the default client.";
  const clientSecret = textInput("Client secret", "password");
  clientSecret.title = "OAuth client secret matching the client ID.";
  const account = textInput("Optional, for example name@gmail.com");
  account.title = "Used to suggest the right Google account during sign-in.";
  const readOnly = checkbox();
  const { control: driveKind, inputs: [ownDrive, sharedDrive] } = radioPair("drive-kind", [["My Drive"], ["Shared drive"]]);
  const sharedDriveId = textInput("Shared drive ID");
  const showDriveKind = () => { sharedDriveId.disabled = !sharedDrive.checked; };
  ownDrive.addEventListener("change", showDriveKind);
  sharedDrive.addEventListener("change", showDriveKind);
  const { control: signIn, inputs: [here, paste] } = radioPair("auth-kind", [["Open browser", "rclone listens on localhost:53682"], ["Paste token", "Finish authentication in the wizard"]]);
  const port = portRow();

  const clientHelp = element("p", "add-remote-help drive-client-help");
  clientHelp.title = "Mountlet uses the credentials included in this build. Custom credentials must belong to the same registration.";
  clientHelp.append(
    linkButton("Setup guide", "https://rclone.org/drive/#making-your-own-client-id"), " · ",
    linkButton("Google OAuth help", "https://developers.google.com/workspace/guides/configure-oauth-consent"),
  );
  const photosHelp = element("p", "add-remote-help", "Google Photos is limited by Google's API. Recent rclone versions can only download media uploaded by rclone, and album writes stay inside the album folder.");
  photosHelp.append(" ", linkButton("rclone Google Photos limits", "https://rclone.org/googlephotos/"));

  const clientRow = settingsRow("OAuth client", client);
  const customRows = [settingsRow("Client ID", clientId), settingsRow("Client secret", clientSecret)];
  const accountRow = settingsRow("Google account", account);
  const readOnlyRow = settingsRow("Google Photos access", checkRow(readOnly, "Read only", "Request read-only Google Photos access. Leave off if you want Mountlet/rclone to upload media."));
  const driveRows = [settingsRow("Drive", driveKind), settingsRow("Shared drive ID", sharedDriveId)];
  const signInRow = settingsRow("Sign-in", signIn);

  let shown = "";
  const handles = (provider: string) => OAUTH_REMOTE_TYPES.has(provider);
  const showClient = () => {
    const custom = handles(shown) && client.value === "custom";
    setVisible(customRows, custom);
    clientId.disabled = clientSecret.disabled = !custom;
    if (!handles(shown)) return;
    if (!custom) clientId.value = clientSecret.value = "";
    else if (saved?.oauthClient === "custom" && !clientId.value && !clientSecret.value) {
      clientId.value = saved.fields.client_id ?? "";
      clientSecret.value = saved.fields.client_secret ?? "";
    }
  };
  client.addEventListener("change", showClient);
  showDriveKind();

  return {
    handles, client,
    rows: [clientRow, clientHelp, ...customRows, accountRow, readOnlyRow, photosHelp, ...driveRows, signInRow, port.row],
    show(provider) {
      const google = isGoogle(provider);
      setVisible([clientRow, signInRow, port.row], handles(provider));
      setVisible([accountRow, photosHelp], google);
      clientHelp.hidden = !google || Boolean(saved);
      readOnlyRow.hidden = provider !== "gphotos";
      setVisible(driveRows, provider === "drive");
      updateOAuthClientOptions(client, provider, availability);
      // A client belongs to one provider, so another provider starts with its default.
      if (!saved && provider !== shown) client.value = defaultOAuthClient(provider, availability);
      shown = provider;
      showClient();
    },
    load({ fields, oauthClient }) {
      const choice = oauthClient ?? "custom";
      selectSaved(client, choice, "Saved client");
      account.value = fields.mountlet_google_account ?? "";
      readOnly.checked = fields.read_only === "true";
      sharedDrive.checked = Boolean(fields.team_drive);
      ownDrive.checked = !sharedDrive.checked;
      sharedDriveId.value = fields.team_drive ?? "";
      showDriveKind();
      here.checked = fields.config_is_local !== "false";
      paste.checked = !here.checked;
      clientSecret.placeholder = "Leave blank to keep saved value";
    },
    keys(provider) {
      const common = ["client_id", "client_secret", "config_is_local"];
      if (provider === "drive") return [...common, "mountlet_google_account", "team_drive"];
      if (provider === "gphotos") return [...common, "mountlet_google_account", "read_only"];
      return common;
    },
    collect(provider, fields) {
      fields.config_is_local = here.checked ? "true" : "false";
      if (saved) {
        fields.client_id = clientId.value.trim();
        fields.client_secret = clientSecret.value;
        if (isGoogle(provider)) fields.mountlet_google_account = googleAccountValue(account.value);
      } else {
        fields.mountlet_oauth_client = client.value;
        if (clientId.value.trim()) fields.client_id = clientId.value.trim();
        if (clientSecret.value.trim()) fields.client_secret = clientSecret.value.trim();
      }
      if (provider === "drive") {
        fields.scope ||= "drive";
        fields.config_team_drive = sharedDrive.checked ? "true" : "false";
        fields.team_drive = sharedDrive.checked ? sharedDriveId.value.trim() : "";
      } else if (provider === "gphotos") {
        fields.read_only = readOnly.checked ? "true" : "false";
        fields.read_size ||= "true";
        fields.config_edit_advanced = "false";
      }
    },
    tutorialRows: () => [clientRow, ...customRows, signInRow],
    signInHere: () => here.checked,
    googleAccount: () => googleAccountValue(account.value),
    checkPort: async () => { if (handles(shown)) await port.check(); },
  };
}
