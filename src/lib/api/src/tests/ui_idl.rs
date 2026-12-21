//! The UI API against its IDL.

use super::*;

#[test]
fn ui_matches_its_idl() {
    use ui::*;
    let i = idl::parse(idl::UI);
    check_method(
        &i,
        CREATE_SURFACE,
        &CreateSurface {
            width: 1,
            height: 1,
            format: "f".into(),
            scale_hint: 1.0,
        },
        &SurfaceReply { surface: 1 },
    );
    check_method(
        &i,
        ATTACH_BUFFER,
        &AttachBuffer {
            surface: 1,
            buffer_index: 0,
            buffer_fd: 0,
            offset: 0,
            stride: 4,
            width: 1,
            height: 1,
        },
        &Empty {},
    );
    let r = Rect {
        x: 0,
        y: 0,
        w: 1,
        h: 1,
    };
    assert_eq!(keys(&r), set(i.type_fields("Rect").unwrap()));
    check_method(
        &i,
        COMMIT,
        &Commit {
            surface: 1,
            buffer_index: 0,
            damage: vec![r],
        },
        &Empty {},
    );
    check_method(
        &i,
        REQUEST_TEXT,
        &RequestText {
            title: "t".into(),
            max_length: 1,
            secret: false,
            subtitle: Some("s".into()),
            initial: Some("i".into()),
            min_length: Some(0),
            done_label: Some("Join".into()),
            layout: Some(TextLayout::Address),
        },
        &Empty {},
    );
    let ev = Event {
        kind: EventKind::Frame,
        surface: Some(1),
        buffer_index: Some(0),
        action: Some("ok".into()),
        text: Some("t".into()),
        visible: Some(true),
        width: Some(1),
        height: Some(1),
        language: Some("fr".into()),
    };
    assert_eq!(keys(&ev), set(i.type_fields("Event").unwrap()));
    check_method(&i, EVENTS, &Empty {}, &EventReply { event: ev });
    for e in [
        ERROR_TOO_LARGE,
        ERROR_BAD_FORMAT,
        ERROR_NO_SUCH_SURFACE,
        ERROR_NO_SUCH_BUFFER,
        ERROR_TOO_MANY_BUFFERS,
        ERROR_BAD_BUFFER,
        ERROR_BUSY,
        ERROR_ALREADY_LISTENING,
    ] {
        check_error(&i, e);
    }
    check_method(
        &i,
        GET_RENDER_NODE,
        &Empty {},
        &RenderNodeReply {
            path: Some("/dev/dri/renderD128".into()),
        },
    );
    check_method(
        &i,
        GET_LANGUAGE,
        &Empty {},
        &LanguageReply {
            language: "fr".into(),
        },
    );
    check_method(
        &i,
        ATTACH_DMABUF,
        &AttachDmabuf {
            surface: 1,
            buffer_index: 0,
            plane_fds: vec![0],
            width: 1920,
            height: 1080,
            fourcc: 875713089,
            modifier: 0,
            offsets: vec![0],
            pitches: vec![7680],
        },
        &Empty {},
    );
    assert_eq!(i.methods.len(), 8);
}
