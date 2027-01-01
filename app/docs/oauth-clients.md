# Mountlet OAuth clients

Release builds can include Mountlet-owned OAuth application credentials for the
six rclone backends that support them. Save both the client ID and client secret
as **GitHub Actions repository secrets in `1100soft/mountlet`**, not Actions
variables. The packaging workflow reads `secrets.MOUNTLET_*`; never commit their
values:

| Provider | Client ID secret | Client secret secret |
| --- | --- | --- |
| Google Drive | `MOUNTLET_DRIVE_CLIENT_ID` | `MOUNTLET_DRIVE_CLIENT_SECRET` |
| Google Photos | `MOUNTLET_GPHOTOS_CLIENT_ID` | `MOUNTLET_GPHOTOS_CLIENT_SECRET` |
| Dropbox | `MOUNTLET_DROPBOX_CLIENT_ID` | `MOUNTLET_DROPBOX_CLIENT_SECRET` |
| Microsoft OneDrive | `MOUNTLET_ONEDRIVE_CLIENT_ID` | `MOUNTLET_ONEDRIVE_CLIENT_SECRET` |
| Box | `MOUNTLET_BOX_CLIENT_ID` | `MOUNTLET_BOX_CLIENT_SECRET` |
| pCloud | `MOUNTLET_PCLOUD_CLIENT_ID` | `MOUNTLET_PCLOUD_CLIENT_SECRET` |

The values are compiled into the desktop executable. They prevent dependence on
rclone's shared clients, but they are public application credentials rather than
confidential server credentials: anyone can extract them from a distributed
binary. Restrict the provider registrations by redirect URI, scopes, application
review, and provider-side quota controls. Never use credentials that grant
application-only or service-account access to user data.

Creation and settings both offer **Mountlet**, **rclone**, and **Custom** OAuth
clients. New remotes default to Mountlet when that provider's client ID is
compiled into the installed build, otherwise rclone. Mountlet is marked
unavailable when the build has no matching ID; choosing rclone explicitly never
injects Mountlet credentials. Rclone's own default may not exist for every provider.
Google settings has one shared client choice for Drive and Photos. Separate
service choices, manual client IDs/secrets, and Drive and Photos paths and flags
are under Advanced options. Choose Mountlet, rclone, or Custom.
Custom offers other Google cards with custom registrations. Missing service
registrations can be entered through the Advanced options link. Drive uses its
Drive client and Photos its Photos client, never the other service's token.
Unrelated edits preserve these copied credentials and the saved category.
Client IDs and secrets always come from the same source; a custom ID never
receives an embedded client's secret. A build-time secret without an ID is ignored.

Adding GitHub secrets does not update an installed binary: rebuild and install
the app before those registrations can be selected. Availability reflects the
installed build, not provider verification or production approval. Existing
remotes retain their source and credentials until explicitly changed. Imported
remotes are classified by their saved client ID, without exposing secrets to
the source dropdown. A client-source change clears the old OAuth token and
requires reauthentication; unrelated settings edits do not rotate credentials.
Authentication does not ask for IDs/secrets again. Mountlet handles rclone's
shared-client warning internally when rclone was selected. If the selected
registration is unavailable, change the client in settings; no credentials are
invented and the flow does not fall back to manual client questions.

GitHub Actions preview (`wip`) and production packages use the same repository
OAuth secrets. A local `tauri dev` or `tauri build` embeds the same
`MOUNTLET_*_CLIENT_ID` and `MOUNTLET_*_CLIENT_SECRET` names from the gitignored
repo-root `.dev.vars` when those variables are not already exported. An
exported variable wins over the file. Rebuild after changing either source;
editing `.dev.vars` does not change an application that is already running.

All browser-based providers must permit rclone's loopback callback. Depending on
the provider, register `http://localhost:53682/` or
`http://127.0.0.1:53682/` exactly as its rclone documentation specifies.

The other supported backends do not have an app-wide OAuth client to register:
iCloud Drive, MEGA, Proton Drive, Koofr, Nextcloud/WebDAV, and S3-compatible
storage authenticate with user credentials, app passwords, access keys, or the
user's chosen endpoint.

For iCloud, use your regular Apple Account password and complete Apple’s
two-factor verification. If the saved session expires, sign in again and
remount. Mountlet pairs one Drive remote and one Photos remote for the same
Apple Account. With an iCloud Photos capable rclone build, the account card
switches between separate Drive and Photos views. After Apple verification,
Mountlet checks that it can list the service before sharing the session.
If verification succeeds but access is still blocked, open the affected service
on iCloud.com and approve any access request on a trusted Apple device. iCloud
Drive mounts refresh directory listings on access after the
cache expires (30 seconds by default). iCloud Photos mounts are read-only.
See [rclone’s iCloud documentation](https://rclone.org/iclouddrive/) for
Apple web access and Advanced Data Protection requirements. See
[Mountlet’s iCloud troubleshooting notes](icloud-troubleshooting.md) for
verification errors and browser checks.

## Your setup checklist

Use `Mountlet` as the public application name. Prepare a public Mountlet homepage,
privacy-policy URL, and support email; providers may request these during review.
Use `https://mountlet.app/` for the homepage and
`https://mountlet.app/privacy` for the privacy policy after deploying the legal
pages. The Terms of Service URL is `https://mountlet.app/terms`.
Create credentials in your developer accounts, then save each pair here:

1. Open the **`1100soft/mountlet` repository → Settings → Secrets and variables
   → Actions → Secrets**. Direct link:
   https://github.com/1100soft/mountlet/settings/secrets/actions.
2. Click **New repository secret** (not **New repository variable**).
3. In **Name**, enter the exact name from the table above. In **Secret**, paste
   the corresponding value from the provider's developer console.
4. Click **Add secret**. Repeat for the matching client-secret entry. Both
   entries belong in the **Secrets** tab, including the client ID.

Use repository secrets for the current workflow. Environment secrets require
the packaging job to reference that GitHub environment; no such environment
selection is currently configured. After saving the secrets, run a new native
package build to embed them in the installers.

Do this once as the app publisher. Mountlet users will only sign in to their own
storage accounts. Registering an app does not automatically grant production
approval, increase quota, or eliminate provider throttling.

### Google Drive

1. Open https://console.cloud.google.com/ and choose **Select a project → New
   project**. Name it `Mountlet Drive`, then select the new project.
2. Open **APIs & Services → Library**, search `Google Drive API`, and click
   **Enable**.
3. Open **Google Auth Platform → Get started**. Enter app name `Mountlet`, your
   support email, audience **External**, and your developer contact email.
4. Under **Branding**, supply your homepage and privacy-policy URLs and verify
   your domain when requested.
5. Under **Data Access → Add or remove scopes**, add this full scope URL:

   ```text
   https://www.googleapis.com/auth/drive
   ```

   Mountlet requests no other scope by default, and each scope needs a
   justification. Users who choose another **scope** in the remote's options
   still see the unverified-app warning.

6. Under **Audience**, add your Google account as a test user.
7. Under **Clients → Create client**, choose **Desktop app**, name it `Mountlet
   Desktop`, and click **Create**. No manually entered redirect URI is needed.
8. In **`1100soft/mountlet` → Settings → Secrets and variables → Actions →
   Secrets**, create two **repository secrets**:

   - **Name:** `MOUNTLET_DRIVE_CLIENT_ID`; **Secret:** the Google **Client ID**.
   - **Name:** `MOUNTLET_DRIVE_CLIENT_SECRET`; **Secret:** the Google **Client
     secret**.

   Click **Add secret** for each. Do not put these in the Variables tab.
9. Test sign-in, then use **Audience → Publish app** and submit verification
   through Google's verification interface. Prepare a video showing Mountlet's
   sign-in and use of the requested scope; see
   [Verification videos for Google](#verification-videos-for-google). Under **What features will you use?**,
   select **Drive sync client**. `drive` is a restricted scope, so the review may
   also require a security assessment, and Google repeats it every year.
   Publishing alone does not complete verification.

Source checked: https://rclone.org/drive/#making-your-own-client-id.

### Google Photos

Repeat the Google Drive checklist with these replacements:

| Field | Enter |
| --- | --- |
| Project name | `Mountlet Photos` |
| API to enable | `Photos Library API` |
| GitHub ID secret | `MOUNTLET_GPHOTOS_CLIENT_ID` |
| GitHub client-secret name | `MOUNTLET_GPHOTOS_CLIENT_SECRET` |

Replace all Drive scopes with:

```text
openid
https://www.googleapis.com/auth/userinfo.profile
https://www.googleapis.com/auth/photoslibrary.appendonly
https://www.googleapis.com/auth/photoslibrary.readonly.appcreateddata
https://www.googleapis.com/auth/photoslibrary.edit.appcreateddata
```

These are all the scopes that rclone 1.75 requests (it writes `userinfo.profile`
as `profile`). Google classifies `photoslibrary.appendonly` as sensitive, so the
app needs verification. If the **Verification Center** says that verification is
not required, a scope is missing under **Data Access**: users then still see the
unverified-app warning, and only 100 new users can ever sign in. Check the
requested scopes again when rclone is updated.

This client only provides access to app-created media; it does not restore access
to the user's whole Google Photos library. Source:
https://rclone.org/googlephotos/#making-your-own-client-id.


### Verification videos for Google

Google asks for a video of each permission in use. On Linux with KDE, record it
from `app/` with:

```bash
python3 scripts/google-demo/record.py sign-in
python3 scripts/google-demo/record.py photos
```

Use `drive` instead of `photos` for the Google Drive permission. The client values
must be in `.dev.vars`.

1. `sign-in` opens Google Chrome with a profile of its own. Sign in to an account
   that shows nothing private, then close the window. To use a passkey, first add
   the extension of your password manager. This is necessary only once.
2. The recording needs nobody. It runs a separate Mountlet on an invisible screen,
   allows the access in that account, films every step, and checks each result in
   Google. It stops if a step has no effect.
3. Watch the video in full before you send it.

With `--rehearse`, a local folder takes the place of Google. Use it after a change
of the interface.

Each recording leaves its files in the account: an album with the time in its name,
or the folder `Project files` in Google Drive, which you must delete before the next
recording of Drive. The profile of the browser stays in
`~/.cache/mountlet-demo-browser`, with the sign-in to Google. Delete that folder
after the last recording.

### Dropbox

1. Open https://www.dropbox.com/developers/apps and click **Create app**.
2. Choose **Scoped access → Full Dropbox**. Name it `Mountlet`; if that global
   name is taken, use `Mountlet by 1100soft`. Click **Create app**.
3. On **Permissions**, enable the following and click **Submit**:

   ```text
   account_info.read
   files.metadata.read
   files.metadata.write
   files.content.read
   files.content.write
   sharing.read
   sharing.write
   ```

4. On **Settings → OAuth 2**, add redirect URI `http://localhost:53682/`.
5. Save **App key** as `MOUNTLET_DROPBOX_CLIENT_ID`. Reveal **App secret** and
   save it as `MOUNTLET_DROPBOX_CLIENT_SECRET`.
6. Enable additional development users for testing. Use **Apply for production**
   when the console permits it; complete the requested app description, branding,
   and review before broad release.

Source checked: https://rclone.org/dropbox/#get-your-own-dropbox-app-id.

### Microsoft OneDrive

These steps match rclone's documented flow, which uses a Web registration and
secret.

1. Open https://portal.azure.com/ and go to **Microsoft Entra ID → App
   registrations → New registration**.
2. Name: `Mountlet`. Supported accounts: **Accounts in any organizational
   directory and personal Microsoft accounts**.
3. Redirect URI platform: **Web**. URI: `http://localhost:53682/`.
   Click **Register**.
4. On **Overview**, save **Application (client) ID** as
   `MOUNTLET_ONEDRIVE_CLIENT_ID`.
5. Open **Certificates & secrets → New client secret**. Description:
   `Mountlet desktop release`. Choose the permitted expiration, click **Add**,
   and immediately save **Value**, not Secret ID, as
   `MOUNTLET_ONEDRIVE_CLIENT_SECRET`. Set a renewal reminder before expiration.
6. Open **API permissions → Add a permission → Microsoft Graph → Delegated
   permissions**. Add `Files.Read`, `Files.ReadWrite`, `Files.Read.All`,
   `Files.ReadWrite.All`, `offline_access`, `User.Read`, and `Sites.Read.All`.
7. Save permissions. Complete publisher verification for organizational users;
   some organizations additionally require their administrator's consent.

Source checked: https://rclone.org/onedrive/#getting-your-own-client-id-and-key.

### Box

1. Open https://app.box.com/developers/console and click **Create New App →
   Custom App**.
2. Name it `Mountlet`, choose purpose **Automation**, and click **Next**.
3. Choose **User Authentication (OAuth 2.0)** and click **Create App**.
4. On **Configuration**, copy **Client ID** to `MOUNTLET_BOX_CLIENT_ID` and
   **Client Secret** to `MOUNTLET_BOX_CLIENT_SECRET` in GitHub.
5. Under **OAuth 2.0 Redirect URI**, add `http://127.0.0.1:53682/`.
6. Under **Application Scopes**, enable **Read all files and folders stored in
   Box** and **Write all files and folders stored in Box**. Save changes.
7. Test with your Box account. For enterprise accounts, users may need their
   Box administrator to approve the app. This user OAuth registration does not
   require a JWT configuration file or service-account credentials.

Source checked: https://rclone.org/box/#get-your-own-box-app-id.

### pCloud

1. Open https://docs.pcloud.com/my_apps/ and sign in with your pCloud account.
2. If **New app** is available, create `Mountlet`, describing it as a desktop
   cloud-storage browser, mount manager, and sync client using rclone.
3. Request/register callback `http://127.0.0.1:53682/` and file read/write
   access. Copy the client ID to `MOUNTLET_PCLOUD_CLIENT_ID` and the client
   secret to `MOUNTLET_PCLOUD_CLIENT_SECRET`.
4. If creation fails or those options are unavailable, contact pCloud support
   through your account and send:

   > Please register an OAuth application for Mountlet, a publicly distributed
   > Windows/macOS/Linux desktop app using rclone to browse, mount, upload,
   > download, and sync each signed-in user's files. We need a client ID and
   > client secret, file read/write access, and the loopback redirect
   > http://127.0.0.1:53682/. Please confirm support for both US and EU accounts
   > and whether embedding these application credentials in desktop releases is
   > permitted. Our homepage is [URL], privacy policy [URL], contact [email].

The signed-in app-creation form could not be verified publicly; treat step 3 as
the requested configuration and obtain pCloud's confirmation before shipping.

After adding or rotating any secret, rebuild every platform installer. Existing
rclone remotes retain the client credentials written when they were created;
changing a release binary does not migrate them or refresh their OAuth tokens.
Editing a remote's client ID or secret in Mountlet settings prompts for
reauthentication for all six OAuth providers. An unchanged masked secret is
preserved. The frontend shares OAuth provider membership, account normalization,
and authentication-change comparison in `app/src/remote_auth.ts`.
