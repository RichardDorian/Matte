//! Freya without its window: what the shell's platform/ is to Slint. It
//! runs the app, lays it out and draws it into our pixels or our OpenGL
//! context. Freya only ships a winit window (freya-winit) and a test runner
//! (freya-testing); this is the part an own backend would start from.

use freya_core::integration::*;
use freya_engine::prelude::*;
use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;
use torin::prelude::Size2D;

pub struct Host {
    runner: Runner,
    tree: Rc<RefCell<Tree>>,
    nodes: NodesState<NodeId>,
    events_tx: futures_channel::mpsc::UnboundedSender<EventsChunk>,
    events_rx: futures_channel::mpsc::UnboundedReceiver<EventsChunk>,
    fonts: FontCollection,
    font_manager: FontMgr,
    fallback: Vec<Cow<'static, str>>,
    size: Size2D,
    scale: f64,
    dirty: bool,
}

impl Host {
    /// `size` in pixels, `scale` pixels per UI pixel; `context` is what the
    /// app's components find with `use_consume`.
    pub fn new<T: Clone + 'static>(
        app: impl Fn() -> Element + 'static,
        size: (u32, u32),
        scale: f64,
        fonts: &[(&'static str, &[u8])],
        context: impl FnOnce() -> T,
    ) -> (Self, T) {
        GlobalContexts::register();
        let size = Size2D::new(size.0 as f32, size.1 as f32);
        let (events_tx, events_rx) = futures_channel::mpsc::unbounded();
        let mut runner = Runner::new(app);
        let tree = Rc::new(RefCell::new(Tree::default()));
        let context = runner.provide_root_context(context);

        let mut provider = TypefaceFontProvider::new();
        let system = FontMgr::default();
        for (name, data) in fonts {
            let face = system
                .new_from_data(SkData::new_copy(data), None)
                .expect("the UI's fonts");
            // Every weight of a variable font, not only its default.
            register_font_typeface(&mut provider, name, face);
        }
        let font_manager: FontMgr = provider.into();
        let mut collection = FontCollection::new();
        collection.set_default_font_manager(system, None);
        collection.set_dynamic_font_manager(font_manager.clone());
        runner.provide_root_context(|| collection.clone());

        let host = Self {
            runner,
            tree,
            nodes: NodesState::default(),
            events_tx,
            events_rx,
            fonts: collection,
            font_manager,
            fallback: fonts.iter().map(|(name, _)| (*name).into()).collect(),
            size,
            scale,
            dirty: true,
        };
        (host, context)
    }

    /// Run what changed and lay it out.
    pub fn update(&mut self) {
        // Nothing listens to layout events here.
        while self.events_rx.try_recv().is_ok() {}
        let mutations = self.runner.sync_and_update();
        if mutations.is_empty() {
            return;
        }
        self.dirty = true;
        let scale = self.scale as f32;
        self.runner.run_in(|| {
            self.tree.borrow_mut().apply_mutations(mutations, scale);
        });
        self.tree.borrow_mut().measure_layout(
            self.size,
            &mut self.fonts,
            &self.font_manager,
            &self.events_tx,
            &mut self.nodes,
            self.scale,
            &self.fallback,
        );
        // Accessibility isn't used: don't let its changes pile up.
        self.tree.borrow_mut().accessibility_diff.clear();
    }

    /// Something changed since the last frame drawn.
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    /// The whole screen: Freya 0.5 has no partial redraw.
    pub fn draw(&mut self, canvas: &Canvas, background: freya_core::prelude::Color) {
        RenderPipeline {
            font_collection: &mut self.fonts,
            font_manager: &self.font_manager,
            canvas,
            tree: &self.tree.borrow(),
            scale_factor: self.scale,
            background,
        }
        .render();
    }
}
