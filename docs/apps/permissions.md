# Permissions and the sandbox

A sandboxed app runs in a container of its own ([decision
0037](../decisions/0037-app-sandbox.md)). By default it reaches its own
files (`/data`, `/cache`, `/tmp`), the screen and the remote, and nothing
else: no network, no drives, no other app. Everything more is declared in
its [manifest](manifest.md), in one of two lists.

**`permissions`** is what the viewer should know of. The App Store and
Settings show them; there is no dialog when the app runs.

| Permission | Lets the app |
|---|---|
| `network` | Use the network. |
| `storage.shared.media:ro` | Read the viewer's drives, through the [storage API](api/README.md#devmattetvstoragev1). |
| `storage.shared.media:rw` | Read and write them. |
| `gpu` | Draw and decode with the box's GPU. |
| `apps.install` | Ask the system to install apps: an app store. |

**`min_api`** is the system APIs it uses, each with the lowest version it
needs: `ui`, `lifecycle`, `storage`, `player`, `content`, `notify`,
`music`, `audio`, `wakelock`. A box that doesn't serve that version refuses the
install, rather than let the app fail later.

An API the app didn't ask for is a socket that isn't in its container:
there is nothing to call. An unknown permission or API fails the install.

System apps are part of the image and run outside the sandbox: they have no
permissions to declare.
