# Phone remote and screen sharing in QEMU

This development prototype runs on the Linux QEMU host. The remote works from
a phone browser. Screen sharing uses ScreenStream on Android and plays in TV
OS through the existing IPTV app. The prototype shares video only.

## Try it

1. Build the current QEMU image with `just image` and launch its
   `run-qemu.sh` script. The screen-sharing test needs an image that includes
   the IPTV and TV apps. Release 0.1.0 supports the remote-only test. The default QMP socket is `qmp.sock` next
   to that script.
2. On the host, run the following command from the repo. Adjust the QMP path
   if you unpacked a release elsewhere. The video relay needs FFmpeg with
   libx264 enabled.

   ```sh
   python3 tools/phone-remote.py --qmp output/qemu/images/qmp.sock --demo
   ```

3. Open the printed pairing link on the host. To use your phone, restart the
   tool with `--bind <host-LAN-IPv4>` and open the new link from the same
   trusted network. Treat the link as a temporary password. Stop the tool to
   revoke it.
4. In TV OS, open **IPTV**, choose **Add** and add the printed playlist URL
   `http://10.0.2.2:8766/phone.m3u`. Use the **Phone screen** channel from
   **TV** to see a generated test pattern.
5. For a real phone, start an **RTSP → Server** session in
   [ScreenStream](https://github.com/dkrivoruchko/screenstream) and grant
   Android's screen capture permission. Restart the host tool with
   `--rtsp 'rtsp://<phone-IP>:<port>/<path>'` in place of `--demo`, using
   the exact URL shown by ScreenStream. Reopen the channel. To end sharing,
   stop ScreenStream on the phone or leave the channel on TV OS.

The QEMU guest reaches the loopback relay through the default user-network
gateway. The phone needs a route to the host for remote commands, and the host
needs a route to the phone for RTSP. Use a private Wi-Fi network or hotspot.
This prototype uses HTTP for the remote and RTSP for screen capture. Both
travel unencrypted on that network. The relay has one active video consumer
and listens only on host loopback. The remote accepts a fixed list of keys
and keeps the QMP socket on the host.

## Proposed TV OS integration

Add an opt-in Phone Remote entry under **Settings → Remotes & devices**.
Have a dedicated, unprivileged receiver handle a short-lived pairing request
and hand allowlisted semantic actions to the shell over a local socket. Let the
TV confirm pairing, show connected phones and revoke access. Keep the receiver
off until enabled. Use encrypted, authenticated sessions before LAN exposure
in a release.

For mirroring, agree on the live video handoff with the player and shell first.
A native Android sender can use [MediaProjection][android]. Investigate the
supported iOS capture APIs separately, as Apple marks the legacy [ReplayKit
broadcast handler][ios] deprecated. Evaluate WebRTC for local encrypted media
and signaling, including the Buildroot dependency and software decode costs.
The shell should own presentation and stop the session when the user leaves
the mirroring view. Start with one sender and video, then decide separately
whether audio and platform-specific receivers are worth adding.

Acceptance for the native implementation includes TV-side confirmation and
revocation, refusal of unpaired actions, switching back to the previous shell
view after disconnect, and explicit capture consent on a physical Android
device. Validate orientation changes, reconnect behavior, latency and resource
usage before enabling it on hardware. Track iOS verification separately.

[android]: https://developer.android.com/reference/android/media/projection/MediaProjection
[ios]: https://developer.apple.com/documentation/replaykit/rpbroadcastsamplehandler
