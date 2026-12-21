//! Live TV as if it played, for headless renders.

use super::*;

impl Shell {
    /// Live TV as if it played (headless renders): channels and a guide in
    /// the store, the second channel on, its banner up. No player.
    pub fn live_demo(&mut self) {
        let channels = self.live_demo_channels();
        let p = "matte.iptv";
        let zap: Vec<ChannelRef> = channels
            .iter()
            .map(|c| ChannelRef {
                provider: p.into(),
                channel: c.id.clone(),
            })
            .collect();
        self.live.session = Some(Session {
            owner: 0,
            channel: channels[1].clone(),
            zap,
            at: 1,
            tune: 1,
            resolving: false,
            error: None,
            on: None,
            next: None,
        });
        self.live_programmes();
        self.player.now = Some(self.live_now_playing());
        self.player.state = Some(PlaybackState::Playing);
        self.nav.open_player();
        self.show_controls();
        self.sync();
    }

    /// The Live tab with the demo's channels (headless renders), focus on
    /// its filters.
    pub fn live_tab_demo(&mut self) {
        self.live_demo_channels();
        self.live_changed();
        self.nav.open_tab(Tab::Live);
        self.nav.home_zone = HomeZone::Apps;
        self.sync();
    }

    /// The demo's four channels and their guide, published as IPTV's.
    fn live_demo_channels(&mut self) -> Vec<LiveChannel> {
        use matte_ipc::app::LiveStream;
        let now = time::now();
        let base = now - now.rem_euclid(1800);
        let names = [
            ("1", "Northwind One"),
            ("2", "Harbour News"),
            ("3", "Copper Sport"),
            ("4", "Atlas Cinema"),
        ];
        let shows = [
            ["Morning Coast", "The Long Table"],
            ["News at Six", "World Desk"],
            ["Match Day Live", "Goals Review"],
            ["Arrival at Dawn", "Copper Coast"],
        ];
        let channels: Vec<LiveChannel> = names
            .iter()
            .map(|(n, name)| LiveChannel {
                id: name.to_lowercase().replace(' ', "-"),
                number: (*n).into(),
                name: (*name).into(),
                source: ChannelSource::Stream(LiveStream {
                    url: format!("http://demo.invalid/{n}.ts"),
                    headers: vec![],
                }),
                ..Default::default()
            })
            .collect();
        let p = "matte.iptv";
        if let Err(e) = self.live.store.publish_lineup(p, channels.clone(), now) {
            log::warn!("live demo: {e}");
        }
        for (k, c) in channels.iter().enumerate() {
            let start = base - 1200 + k as i64 * 300;
            let guide = vec![
                Programme {
                    start,
                    end: base + 1800,
                    title: shows[k][0].into(),
                    description: "What is on now, as the guide says it.".into(),
                    categories: vec!["News".into()],
                    episode: "S2 E4".into(),
                    ..Default::default()
                },
                Programme {
                    start: base + 1800,
                    end: base + 5400,
                    title: shows[k][1].into(),
                    ..Default::default()
                },
            ];
            let _ = self.live.store.publish_guide(p, &c.id, guide, now);
        }
        self.live.revision += 1;
        channels
    }

    /// `live_demo`, paused 2:31 behind live with 8 minutes kept.
    pub fn live_demo_paused(&mut self) {
        self.live_demo();
        self.player.timeshift = Some(super::player::Timeshift {
            behind_ms: 151_000,
            window_ms: 480_000,
        });
        self.player.state = Some(PlaybackState::Paused);
        self.live_programmes();
        self.show_controls();
        self.sync();
    }
}
