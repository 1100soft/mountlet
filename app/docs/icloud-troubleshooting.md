# iCloud sign-in troubleshooting

Apple verification and file access are separate steps. Mountlet uses rclone to
sign in directly to Apple and checks that it can list the selected service
before treating sign-in as successful. A code displayed on a trusted device
confirms that Apple received a sign-in request. The code alone does not confirm
that Apple issued a usable session for Drive or Photos.

## When verification succeeds but files still won't open

1. Open the affected service on [iCloud.com](https://www.icloud.com/) using the
   same Apple Account. Check that you can see your files or photos.
2. If the website sign-in fails, try another browser. Approve any request for
   **data access** on a trusted Apple device as well as entering the sign-in
   code. If Advanced Data Protection is enabled, see
   [Apple's web access instructions](https://support.apple.com/en-gb/102630).
3. Once the service opens on the web, retry **Sign in** on that remote in
   Mountlet. If it fails again, report whether Drive or Photos was affected,
   whether the web service worked, and whether Apple asked for data approval.
   Leave passwords, verification codes and session cookies out of the report.

## What the Firefox result tells us

In the reported case, iCloud web sign-in failed in Brave and succeeded in
Firefox. Mountlet's next attempt then succeeded. The sequence makes the browser
check a useful troubleshooting step. It does not establish why Brave failed or
whether Firefox caused Mountlet's recovery.

[rclone's iCloud authentication code](https://github.com/rclone/rclone/blob/v1.75.0/backend/iclouddrive/icloud.go)
runs its own Apple sign-in flow and stores its own trust token and cookies.
Mountlet does not import a browser session. Apple documents a separate
trusted-device approval for temporary access to categories such as files and
photos under Advanced Data Protection. rclone also documents an Apple
data-access step after verification. An approval or a temporary Apple session
problem clearing between attempts could explain the sequence, but neither was
confirmed in this case.
[Apple's web access documentation](https://support.apple.com/en-gb/102630) ·
[rclone's iCloud troubleshooting](https://rclone.org/iclouddrive/#troubleshooting)
