// The form for adding a remote and for changing one. The controls for each provider are in
// `oauth_fields.ts` and `provider_fields.ts`.

import { startFormTutorial } from "./add_remote_tutorial.ts";
import { createRemote, driveOauthSources, oauthClientAvailability, openRcloneConfigTerminal, type RemoteConfigData, type SaveRemoteConfigRequest } from "./backend.ts";
import { closeOpenDialog, createDialog, showError } from "./dialogs.ts";
import { element } from "./dom.ts";
import { changeCheck, checkbox, checkRow, isOn, selectInput, selectSaved, settingsRow, textInput, type Choices, type FormField } from "./form_fields.ts";
import { actionIcon } from "./icons.ts";
import { oauthGroup } from "./oauth_fields.ts";
import { accountGroups, isNextcloud, NAME_PLACEHOLDERS, newS3Options, PROVIDERS, s3Group, webdavGroup, type Fields } from "./provider_fields.ts";

export interface AddRemoteResult {
  remoteId: string;
  provider: string;
  mountAfter: boolean;
  localAuth?: boolean;
}

export interface AddRemoteDialogOptions {
  tutorial?: boolean;
  onTutorialSkip?: () => void;
  edit?: {
    config: RemoteConfigData;
    /** Resolves to null if the user decides against it. The form then stays open. */
    save: (request: SaveRemoteConfigRequest) => Promise<string | null>;
    remove: () => Promise<boolean>;
  };
}

/** The last choice: rclone asks its own questions in a terminal. */
const EXTERNAL = "__external__";

/** Mountlet has its own controls for these two flags. */
const FLAG_CONTROLS = ["--read-only", "--allow-other"];

const OPTION_CHOICES: Record<string, Choices> = {
  scope: [["", "Default"], ["drive", "Full Drive access"], ["drive.readonly", "Read only"], ["drive.file", "App files"], ["drive.appfolder", "App folder"], ["drive.metadata.readonly", "Names and metadata"]],
  drive_type: [["", "Default"], ["personal", "Personal"], ["business", "Business"], ["documentLibrary", "SharePoint library"]],
};
const OPTION_SWITCHES = ["shared_with_me", "env_auth", "enable_caching", "read_size", "include_archived"];

/** The settings of the drive, and the saved options that have no control of their own. */
function savedOptions(saved: RemoteConfigData, knownKeys: readonly string[]) {
  const mountPath = textInput("Default folder");
  mountPath.value = saved.mountPath;
  const remotePath = textInput("Optional remote folder");
  remotePath.value = saved.remotePath;
  const autoMount = selectInput([["", "App default"], ["true", "Enabled"], ["false", "Disabled"]], String(saved.autoMount ?? ""));
  const flags = saved.mountFlags.split(/\s+/).filter(Boolean);
  const [readOnly, allowOther] = FLAG_CONTROLS.map(flag => checkbox(flags.includes(flag)));
  const mountFlags = textInput("Additional rclone flags");
  mountFlags.value = flags.filter(flag => !FLAG_CONTROLS.includes(flag)).join(" ");

  const options = element("details", "remote-advanced");
  options.append(element("summary", "", "Options"), settingsRow("Local folder", mountPath));
  // The bucket is the path of an S3 remote.
  if (saved.provider !== "s3") options.append(settingsRow("Remote path", remotePath));
  options.append(settingsRow("Auto-mount", autoMount), settingsRow("Read-only mount", readOnly), settingsRow("Allow other users", allowOther), settingsRow("Mount flags", mountFlags));

  const others = new Map<string, FormField>();
  for (const [key, value] of Object.entries(saved.fields)) {
    if (knownKeys.includes(key)) continue;
    let field: FormField;
    if (OPTION_CHOICES[key]) { field = selectInput(OPTION_CHOICES[key]); selectSaved(field, value); }
    else if (OPTION_SWITCHES.includes(key)) { field = checkbox(isOn(value)); field.className = "settings-input"; }
    else { field = textInput("", saved.secretFields.includes(key) ? "password" : "text"); field.value = value; }
    others.set(key, field);
    options.append(settingsRow(key.replaceAll("_", " "), field));
  }
  return {
    options,
    collect(fields: Fields) {
      for (const [key, field] of others) fields[key] = field instanceof HTMLInputElement && field.type === "checkbox" ? String(field.checked) : field.value;
    },
    mount: () => ({
      mountPath: mountPath.value,
      remotePath: remotePath.value.trim(),
      mountFlags: [mountFlags.value.trim(), readOnly.checked ? "--read-only" : "", allowOther.checked ? "--allow-other" : ""].filter(Boolean).join(" "),
      autoMount: autoMount.value === "" ? null : autoMount.value === "true",
    }),
  };
}

export async function openAddRemoteDialog(options: AddRemoteDialogOptions = {}): Promise<AddRemoteResult | "external" | null> {
  const [sources, availability] = await Promise.all([driveOauthSources().catch(() => []), oauthClientAvailability()]);
  closeOpenDialog();
  const { edit } = options;
  const saved = edit?.config;
  const { dialog, actions, show, close } = createDialog("remote-config-dialog", saved ? `${saved.alias} settings` : "Add remote");

  const provider = selectInput(PROVIDERS.map(([label, type]) => [type, label]));
  const name = textInput();
  const nameRow = settingsRow("Remote name", name);
  const mountAfter = checkbox(true);
  const mountRow = checkRow(mountAfter, "Mount after creating", "Mount the new remote as an operating-system folder after setup succeeds.");
  const oauth = oauthGroup(sources, availability, saved);
  const s3 = s3Group();
  const webdav = webdavGroup();
  const groups = [oauth, s3, webdav, ...accountGroups()];
  const chosenGroup = () => groups.find(group => group.handles(provider.value));

  let more: ReturnType<typeof savedOptions> | undefined;
  if (saved) {
    selectSaved(provider, isNextcloud(saved) ? "nextcloud" : saved.provider, saved.providerLabel);
    provider.disabled = true;
    name.value = saved.alias;
    chosenGroup()?.load(saved);
    more = savedOptions(saved, chosenGroup()?.keys(saved.provider) ?? []);
  }

  const form = element("form", "add-remote-form");
  form.append(settingsRow("Provider", provider), nameRow, ...groups.flatMap(group => group.rows), mountRow, ...more ? [more.options] : []);
  const showProvider = () => {
    name.placeholder = NAME_PLACEHOLDERS[provider.value] || "Cloud storage";
    nameRow.hidden = provider.value === EXTERNAL;
    mountRow.hidden = Boolean(saved) || provider.value === EXTERNAL;
    for (const group of groups) group.show(provider.value);
    void oauth.checkPort();
  };
  provider.addEventListener("change", showProvider);
  showProvider();

  const collect = (): Fields => {
    const fields: Fields = { ...saved?.fields };
    more?.collect(fields);
    chosenGroup()?.collect(provider.value, fields);
    return fields;
  };
  const untouched = collect();
  /** What the user did not change stays as it was saved, also if the form shows it in another way. */
  const changedFields = (config: RemoteConfigData): Fields => {
    const fields = collect();
    for (const [key, value] of Object.entries(fields)) {
      // A blank client is an answer: the client is not custom, or its ID is still missing.
      if (value !== untouched[key] || key === "client_id" || key === "client_secret") continue;
      if (Object.hasOwn(config.fields, key)) fields[key] = config.fields[key];
      else delete fields[key];
    }
    return fields;
  };

  const save = actionIcon("", saved ? "Save" : "Add remote");
  save.classList.add("primary");
  save.dataset.dialogConfirm = "true";
  const cancel = actionIcon("", "Cancel");
  cancel.dataset.dialogCancel = "true";
  cancel.addEventListener("click", close);
  form.addEventListener("submit", event => { event.preventDefault(); save.click(); });
  if (saved) {
    const changed = changeCheck(form);
    const update = () => { save.disabled = !changed(); };
    form.addEventListener("input", update);
    form.addEventListener("change", update);
    update();
  }

  let result: AddRemoteResult | "external" | null = null;
  const submit = async () => {
    const type = provider.value;
    if (type === EXTERNAL) { await openRcloneConfigTerminal(); result = "external"; close(); return; }
    const alias = name.value.trim();
    if (/[:@/\\\r\n]/.test(alias)) throw new Error("Use a name without ':', '@', line breaks, or path separators.");
    const backend = type === "nextcloud" ? "webdav" : type;
    if (edit && saved && more) {
      const mount = more.mount();
      const remoteId = await edit.save({
        remoteId: saved.id, alias, ...mount, remotePath: s3.handles(type) ? s3.bucket() : mount.remotePath,
        fields: changedFields(saved), oauthClient: oauth.handles(type) ? oauth.client.value : undefined,
      });
      if (!remoteId) return;
      result = { remoteId, provider: backend, mountAfter: false };
    } else {
      const fields = collect();
      if (s3.handles(type)) Object.assign(fields, newS3Options(fields.provider));
      const suffix = s3.handles(type) ? s3.suffix() : type === "webdav" ? webdav.suffix() : PROVIDERS.find(item => item[1] === type)?.[2] ?? type;
      const remoteId = await createRemote({
        alias, provider: backend, providerLabel: suffix, fields,
        googleAccount: oauth.googleAccount(), remotePath: s3.handles(type) ? s3.bucket() : "",
      });
      result = { remoteId, provider: backend, mountAfter: mountAfter.checked, localAuth: oauth.signInHere() };
    }
    close();
  };
  let saving: Promise<void> | null = null;
  save.addEventListener("click", () => {
    if (saving) return;
    if (provider.value !== EXTERNAL && !name.value.trim()) { name.focus(); return; }
    save.disabled = true;
    saving = submit()
      .catch(error => showError(saved ? "Remote settings" : provider.value === EXTERNAL ? "rclone config" : "Add remote", error))
      .finally(() => { saving = null; save.disabled = false; });
  });
  if (edit) {
    const remove = actionIcon("", "Delete");
    remove.classList.add("danger");
    remove.addEventListener("click", async () => {
      if (saving) return;
      remove.disabled = true;
      try { if (await edit.remove()) close(); }
      catch (error) { await showError("Delete remote", error); }
      finally { remove.disabled = false; }
    });
    actions.append(remove);
  }
  actions.append(cancel, save);
  dialog.append(form, actions);
  const closed = show(name);
  if (options.tutorial) startFormTutorial({
    dialog, provider, name, client: oauth.client, create: save, mountRow,
    detailRows: () => chosenGroup()?.tutorialRows(provider.value) ?? [], skipped: options.onTutorialSkip,
  });
  const portTimer = window.setInterval(() => void oauth.checkPort(), 1500);
  await closed;
  window.clearInterval(portTimer);
  // If the form was closed while saving, the remote can exist all the same.
  await saving;
  return result;
}
