//! The content API against its IDL.

use super::*;

#[test]
fn content_matches_its_idl() {
    use content::*;
    let i = idl::parse(idl::CONTENT);
    let item = Item {
        id: "i".into(),
        title: "t".into(),
        subtitle: Some("s".into()),
        uri: "u".into(),
        picture: Some("/data/p".into()),
        progress: Some(0.5),
        featured: Some(Featured {
            kind: FeaturedKind::Movie,
            year: 2000,
            genres: Some(vec![]),
            runtime_min: Some(1),
            seasons: Some(1),
            rating: Some("r".into()),
            overview: "o".into(),
            backdrop: "/data/b".into(),
            logo: Some("/data/l".into()),
        }),
    };
    assert_eq!(keys(&item), set(i.type_fields("Item").unwrap()));
    assert_eq!(
        keys(item.featured.as_ref().unwrap()),
        set(i.type_fields("Featured").unwrap())
    );
    let p = Publish {
        id: "c".into(),
        kind: Kind::ContinueWatching,
        title: Some("t".into()),
        items: vec![item],
    };
    assert_eq!(serde_json::to_value(p.kind).unwrap(), "continue_watching");
    check_method(&i, PUBLISH, &p, &Empty {});
    check_method(&i, UNPUBLISH, &Unpublish { id: "c".into() }, &Empty {});
    for e in [ERROR_REFUSED, ERROR_BAD_PICTURE] {
        check_error(&i, e);
    }
    assert_eq!(i.methods.len(), 2);
}
