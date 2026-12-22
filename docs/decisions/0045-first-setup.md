# 0045: First setup, a few steps of Settings before Home

**Decision.** A box never set up shows setup before Home: the Settings app,
opened on `settings:setup`, a step at a time. The steps are the questions
nothing can answer for the viewer; every other setting keeps the default it
already has, with its reasons (decisions 0004, 0013, 0025 and others).

| Step | What it holds |
|---|---|
| Language | "Which language do you speak?": the languages themselves, each in itself, no Continue, focus on English. The screen turns to the language focused before it is chosen, so a viewer finds their own; OK chooses it and goes on. Every step after it is in it (decision 0066), and the keyboard layout is the language's until a country says better |
| Location | "Where are you?": General > Language & region > Location's countries, those where the language is spoken most first, no Continue, focus on the first one: OK on a country chooses it (and its city, in a country with several) and goes on. Before Network: a Wi-Fi password is typed with the layout it sets |
| Name | System > Name's names, in the language ("Téléviseur", "TV du salon"), no Continue: OK on one chooses it and goes on; **Another name** to type one (decision 0064). Before Network: DHCP gives the router this name |
| Network | Wi-Fi as Settings shows it, without VPN or Ethernet. Continue says how: **Continue with Ethernet** (or Wi-Fi); **Skip for now** when not connected: files and discs play without a network |
| Updates | Automatic updates, on (decision 0054) |
| Done | "Welcome to your new TV" on the whole screen, then Home by itself (OK goes at once) |

**Two questions, the rest inferred.** The viewer says which language they
speak and where they are; what follows from the two isn't asked:

- **Time zone**: the country's, when it has one. A country with several
  (the United States, Canada, Russia, Brazil, Australia...) opens its
  cities, with the part of the country each is for ("Eastern (most
  areas)"), as part of the same question.
- **Keyboard layout**: the one keyboards sold in that country have, among
  those there are (French AZERTY in France and Belgium, German QWERTZ in
  Germany, Austria and Switzerland, US elsewhere where English is spoken),
  else the language's. Only in setup: choosing a country later in Settings
  suggests the layout under Language instead of changing it.
- **Country** is saved (`country`, ISO 3166) for what needs it later.

Country names come from tzdata, in English (decision 0066). System >
Location, Time zone and the layout rows change each of them later.

**Settings' own rows.** Each step's rows are taken from the Settings page
it is about (`rows/setup.rs` keeps the rows it wants by what OK does on
them), so a setting still lives in one place (decision 0019) and setup opens
the same sub-pages and Choice screens. Continue is the first row of each
step, except where the choices are the answer (Language, Location,
Name); a value
chosen that answers the step (a language, a country or its city, a name)
goes on to the next step as Continue would, while switches stay on the
step; Back goes to the step before once the pages opened from a step are
closed. Nothing is saved by setup itself except that it is done: each
choice is saved when it is made, as in Settings.

**One question per screen.** Setup has its own screen (`ui/setup.slint`),
not the categories: on the left the step's icon, its question in large
type, what it is for (the Continue row's description, moved there) and
the progress as dots; on the right the choices, focus always in them, a
short list centred, a long one scrolling. The ground has a soft light from
the upper left. Pages opened from a step (a country's cities, a Wi-Fi
network) keep the left side with their own title.

**The welcome.** The last step isn't a page: the light swells from the
middle of the screen, "Welcome to your new TV" rises into place, stays,
then grows towards the viewer and fades to the bare ground, 3.6 seconds in
all; setup is then done and Home comes in over that ground. With Reduce
motion, only fades. The screen doesn't go back to Settings' pages between
the welcome and Home.

**Wi-Fi follows the cable.** Until the Network step is passed, setup
keeps Wi-Fi off while Ethernet is connected and on while it isn't (unless
Wi-Fi is joined, or netd hasn't said yet): the cable does the work, and a
radio scanning for nothing is noise for the neighbours and for Bluetooth.
Network says so, the switch is right under Continue, and once the viewer
has used it setup never touches it again. After setup, it is the viewer's
switch as in Settings: unplugging the cable doesn't turn Wi-Fi back on.

**No remote to pair.** A keyboard, a USB remote, a game controller or
the TV's remote (CEC) all work before setup starts; a Bluetooth remote is
paired from Settings > Bluetooth, never by a scan started without
asking, which would pair whatever is in range.

**When it shows.** `setup_version` in settings.toml: below
`SETUP_VERSION` (1), the shell opens setup when the splash ends, under
the splash: it stays, its line still sweeping, until Settings has drawn
its first frame (8 s at most), so the box goes from the splash straight to
the first question, never through Settings opening; keys wait meanwhile.
Home, Menu and a held Home do nothing until Settings saves it. A step added later
for boxes already set up raises `SETUP_VERSION`. A box with no settings file
has 0; a file written before the key existed is a box in use and reads as 1,
so an update doesn't show setup to someone using the box. The shell starts
setup again if Settings stops without saving it, three times, then gives way
to Home with a toast: a broken Settings must not lock the viewer out. A
power cut keeps every choice made; setup starts again at Language.

**Left out.** Accounts and usage reports (there are none), installing apps
(the App Store does it, on Home), the picture and the sound (Auto and the
device plugged in last are right nearly always, and Settings has them),
Screen saver and Power button (their defaults are fine and a visit to
Settings away).

**Testing.** `qemu-smoke.py` starts on a new data partition, so it goes
through setup (Home pressed there first, which must do nothing) and checks
the second boot goes to Home. `qemu-apps.py` marks setup done from the
serial shell. Headless shell renders start on Home; Settings renders setup
with `open:settings:setup`.
