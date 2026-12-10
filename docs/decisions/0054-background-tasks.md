# 0054: Background tasks

**Decision.** An app may hold a *background task* (issue #85): while it
does, leaving it (Back, Home) doesn't stop it. It goes on without a screen
until it ends the task, then stops. Decision 0022 stops apps when they are
left; this is the one exception, and the app asks for it.

**How.** `AppRequest::Background { task: Some("Installing Jellyfin") }`
starts it (the SDK's `App::background(Some(..))`), `task: None` ends it.
The shell keeps the run with those started without a screen for Live TV
(decision 0034): it is told nothing, draws nothing, and opening the app
again brings that same run back on screen. Without a screen it may
notify, publish and use the system API (a system app); everything else
(playing, the keyboard, frames) is ignored, as for channel providers. A
task ended while on screen changes nothing.

**Who uses it.** The App Store, for an install, an update or a removal:
it starts the task with the job and ends it once done, after a
notification kept in the history ("Jellyfin is installed: it's on Home"),
so the viewer hears of it wherever they are. OCI installs already went on
in appd when the Store went away; packages unpacked by the Store itself
(decision 0029) didn't, and progress was lost either way.

**Limits.** One run per app, as before. There is no list of tasks on
screen yet, and nothing stops a task that never ends but the app's own
exit: system apps are ours. Sandboxed apps can't ask for one yet (no
Varlink method); they will need a permission when they can.
