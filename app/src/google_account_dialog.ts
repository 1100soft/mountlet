// The settings of a Google account that has both Drive and Photos: what the two share, and
// under "Advanced options" what each has for itself.

import { driveOauthSources, oauthClientAvailability, type RemoteConfigData, type SaveRemoteConfigRequest } from "./backend.ts";
import { closeOpenDialog, createDialog, showError } from "./dialogs.ts";
import { element } from "./dom.ts";
import { changeCheck, checkbox, isOn, selectInput, selectSaved, settingsRow, textButton, textInput, type Choices } from "./form_fields.ts";
import { actionIcon, providerIcon } from "./icons.ts";
import type { Fields } from "./provider_fields.ts";
import { googleAccountValue, OAUTH_CLIENT_OPTIONS } from "./remote_auth.ts";

const SWITCHES = ["read_only", "read_size", "include_archived", "shared_with_me"];
/** These have a control of their own. */
const OWN_CONTROLS = ["client_id", "client_secret", "mountlet_google_account", "config_is_local"];

const serviceName = ({ provider }: RemoteConfigData): string => provider === "drive" ? "Drive" : "Photos";
const usesCustomClient = ({ oauthClient }: RemoteConfigData): boolean => oauthClient === "custom" || Boolean(oauthClient?.startsWith("reuse:"));

function savedInput(value: string, secret = false): HTMLInputElement {
  const field = textInput("", secret ? "password" : "text");
  field.value = value;
  return field;
}

function serviceGroup(config: RemoteConfigData): HTMLFieldSetElement {
  const legend = element("legend");
  legend.title = serviceName(config);
  legend.setAttribute("aria-label", legend.title);
  legend.append(providerIcon(config.provider === "drive" ? "drive" : "gphotos"));
  const group = element("fieldset");
  group.append(legend);
  return group;
}

/**
 * The controls of one service. `commonClient` is the client that both use, if they use the
 * same. `sharedClient` resolves the shared choice for this service.
 */
function serviceControls(config: RemoteConfigData, commonClient: string | null, available: boolean, sharedClient: () => string) {
  const client = selectInput([["", "Shared choice"], ...OAUTH_CLIENT_OPTIONS]);
  client.dataset.googleServiceClient = config.provider;
  selectSaved(client, config.oauthClient ?? "rclone", "Saved client");
  if (config.oauthClient === commonClient) client.value = "";
  [...client.options].find(option => option.value === "mountlet")!.disabled = !available;
  const custom = usesCustomClient(config);
  const id = savedInput(custom ? config.fields.client_id ?? "" : "");
  const secret = savedInput(custom ? config.fields.client_secret ?? "" : "", true);
  const customRows = [settingsRow("Client ID", id), settingsRow("Client secret", secret)];
  const credentials = serviceGroup(config);
  credentials.append(settingsRow("OAuth client", client), ...customRows);

  const mountPath = savedInput(config.mountPath);
  const remotePath = savedInput(config.remotePath);
  const mountFlags = savedInput(config.mountFlags);
  const options = serviceGroup(config);
  options.append(settingsRow("Local folder", mountPath), settingsRow("Remote path", remotePath), settingsRow("Mount flags", mountFlags));
  const others = Object.entries(config.fields).filter(([key]) => !OWN_CONTROLS.includes(key)).map(([key, value]) => {
    const isSwitch = SWITCHES.includes(key);
    const field = isSwitch ? checkbox(isOn(value)) : savedInput(value, config.secretFields.includes(key));
    field.className = "settings-input";
    options.append(settingsRow(key.replaceAll("_", " "), field));
    const read = () => isSwitch ? String(field.checked) : field.value;
    return { key, read, before: read() };
  });

  const chosenClient = () => client.value || sharedClient();
  const showClient = () => customRows.forEach(row => { row.hidden = chosenClient() !== "custom"; });
  client.addEventListener("change", showClient);
  showClient();
  return {
    config, options, credentials, chosenClient,
    /** The shared choice has changed, and counts for both services. */
    useShared() { client.value = ""; showClient(); },
    needsClientId: () => chosenClient() === "custom" && !id.value.trim(),
    collect() {
      const fields: Fields = { ...config.fields };
      for (const { key, read, before } of others) if (read() !== before) fields[key] = read();
      if (chosenClient() === "custom") {
        fields.client_id = id.value.trim();
        fields.client_secret = secret.value;
        if (!fields.client_id) throw Error(`Enter the ${serviceName(config)} client ID in Advanced options.`);
      }
      return { mountPath: mountPath.value, remotePath: remotePath.value, mountFlags: mountFlags.value, fields };
    },
  };
}

/** Resolves to the ID to show afterwards, or to null if nothing was saved. */
export async function openGoogleAccountDialog(configs: readonly RemoteConfigData[], handlers: {
  save: (requests: SaveRemoteConfigRequest[]) => Promise<string | null>;
  remove: () => Promise<boolean>;
}): Promise<string | null> {
  const [availability, sources] = await Promise.all([oauthClientAvailability(), driveOauthSources()]);
  closeOpenDialog();
  const primary = configs.find(config => config.provider === "drive") ?? configs[0];
  const { dialog, actions, show, close } = createDialog("remote-config-dialog google-account-dialog", `${primary.alias} settings`);

  // Null if the services differ and no shared choice was saved.
  const savedClient = primary.googleSharedClient
    ?? (configs.every(config => config.oauthClient === primary.oauthClient) ? primary.oauthClient ?? "rclone" : null);
  const savedReuse = savedClient?.startsWith("reuse:") ? savedClient : null;
  const customSources = sources.filter(source => !configs.some(config => config.id === source.remoteId) && (source.driveCustom || source.photosCustom));

  const alias = savedInput(primary.alias);
  const savedAccount = primary.fields.mountlet_google_account ?? "";
  const account = savedInput(savedAccount);
  const client = selectInput(OAUTH_CLIENT_OPTIONS, savedClient === null || savedReuse ? "custom" : savedClient);
  client.dataset.googleSharedClient = "true";
  const mountletOption = [...client.options].find(option => option.value === "mountlet")!;
  mountletOption.disabled = !configs.every(config => availability[config.provider]);
  if (mountletOption.disabled) mountletOption.text = "Mountlet (unavailable)";
  const reuse = selectInput([["custom", "This account"], ...customSources.map(source => [`reuse:${source.remoteId}`, source.label] as const)]);
  reuse.dataset.googleCustomSource = "true";
  if (savedReuse) selectSaved(reuse, savedReuse, "Saved custom clients");
  const reuseRow = settingsRow("Custom clients", reuse);
  const signInOf = (config: RemoteConfigData) => config.fields.config_is_local ?? "true";
  const savedSignIn = configs.every(config => signInOf(config) === signInOf(primary)) ? signInOf(primary) : "saved";
  const signIn = selectInput([["saved", "Saved settings"], ["true", "Browser"], ["false", "Paste token"]] satisfies Choices, savedSignIn);
  const autoMount = selectInput([["", "App default"], ["true", "Enabled"], ["false", "Disabled"]], String(primary.autoMount ?? ""));
  autoMount.dataset.googleAutoMount = "true";

  const sharedChoice = () => client.value === "custom" ? reuse.value : client.value;
  const services = configs.map(config => serviceControls(config, savedClient, availability[config.provider], () => {
    const shared = sharedChoice();
    const source = customSources.find(item => `reuse:${item.remoteId}` === shared);
    // The other account may have a custom client for only one of the services.
    return source && !(config.provider === "drive" ? source.driveCustom : source.photosCustom) ? "custom" : shared;
  }));

  const advanced = element("details", "remote-advanced");
  advanced.append(element("summary", "", "Advanced options"), ...services.flatMap(service => [service.options, service.credentials]));
  const guidance = textButton("", () => { advanced.open = true; advanced.scrollIntoView({ block: "nearest" }); }, "add-remote-help");
  const showGuidance = () => {
    reuseRow.hidden = client.value !== "custom";
    const missing = services.filter(service => service.needsClientId()).map(({ config }) => serviceName(config));
    guidance.hidden = client.value !== "custom" || !missing.length;
    guidance.textContent = `Configure ${missing.join(" and ")} custom client in Advanced options`;
  };
  let sharedChanged = false;
  const changeShared = () => {
    sharedChanged = true;
    for (const service of services) service.useShared();
  };
  client.addEventListener("change", changeShared);
  reuse.addEventListener("change", changeShared);

  const form = element("form", "add-remote-form");
  form.append(
    settingsRow("Remote name", alias), settingsRow("Google account", account), settingsRow("OAuth client", client), reuseRow,
    settingsRow("Sign in", signIn), settingsRow("Auto-mount", autoMount),
    element("p", "add-remote-help", "Google Photos can download only media uploaded through the app's rclone client. Album writes stay inside the album folder."),
    guidance, advanced,
  );

  const collect = (): SaveRemoteConfigRequest[] => services.map(service => {
    const { config } = service;
    const request = service.collect();
    if (account.value !== savedAccount) request.fields.mountlet_google_account = googleAccountValue(account.value);
    if (signIn.value !== "saved" && signIn.value !== savedSignIn) request.fields.config_is_local = signIn.value;
    return {
      ...request, remoteId: config.id,
      alias: alias.value === primary.alias ? config.alias : alias.value.trim(),
      autoMount: autoMount.value === "" ? null : autoMount.value === "true",
      oauthClient: service.chosenClient(),
      googleSharedClient: !sharedChanged && savedClient === null ? undefined : sharedChoice(),
    };
  });

  const remove = actionIcon("", "Delete");
  const cancel = actionIcon("", "Cancel");
  const save = actionIcon("", "Save");
  remove.classList.add("danger");
  save.classList.add("primary");
  save.dataset.dialogConfirm = "true";
  cancel.dataset.dialogCancel = "true";
  actions.append(remove, cancel, save);
  dialog.append(form, actions);
  const changed = changeCheck(form);
  let work: Promise<void> | null = null;
  const update = () => { showGuidance(); save.disabled = Boolean(work) || !changed(); };
  form.addEventListener("input", update);
  form.addEventListener("change", update);
  update();

  let result: string | null = null;
  /** Runs one thing at a time. The form cannot be closed by its button meanwhile. */
  const run = (title: string, action: () => Promise<void>) => {
    if (work) return;
    save.disabled = remove.disabled = true;
    work = action().catch(error => showError(title, error)).finally(() => {
      work = null;
      remove.disabled = false;
      update();
    });
  };
  const submit = () => {
    if (save.disabled) return;
    run("Google settings", async () => {
      try { result = await handlers.save(collect()); }
      catch (error) { advanced.open = true; throw error; }
      if (result) close();
    });
  };
  save.addEventListener("click", submit);
  form.addEventListener("submit", event => { event.preventDefault(); submit(); });
  remove.addEventListener("click", () => run("Delete remote", async () => { if (await handlers.remove()) close(); }));
  cancel.addEventListener("click", () => { if (!work) close(); });
  await show(cancel);
  await work;
  return result;
}
