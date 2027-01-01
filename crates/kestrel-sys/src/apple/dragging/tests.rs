use super::*;
use crate::{
    Error,
    apple::{CfString, app::action, pool},
};
use std::ffi::CStr;

fn url(make: &'static CStr, text: &str) -> Id {
    let text = CfString::new(text).unwrap();
    required(object_arg(class(c"NSURL").unwrap(), make, text.as_ptr())).unwrap()
}

fn holding(urls: &[Id], run: impl FnOnce(Id)) {
    pool(|_| {
        let boards = class(c"NSPasteboard").unwrap();
        let board = required(get(boards, c"pasteboardWithUniqueName")).unwrap();
        action(board, c"clearContents");
        let all = required(get(class(c"NSMutableArray").unwrap(), c"array")).unwrap();
        for url in urls {
            set(all, c"addObject:", url.as_ptr());
        }
        assert!(crate::apple::app::query(board, c"writeObjects:", all));
        run(board);
        action(board, c"releaseGlobally")
    })
}

#[test]
fn only_files_are_read_from_a_drag() {
    pool(|_| {
        let file = |path: &str| url(c"fileURLWithPath:", path);
        let web = url(c"URLWithString:", "https://example.com/a.png");
        let mixed = [file("/tmp/그림 1.png"), web, file("/tmp/b.pdf")];
        holding(&mixed, |board| {
            let read = files(board).unwrap();
            let read: Vec<_> = read.iter().map(|path| path.to_str().unwrap()).collect();
            let apart = "/tmp/\u{1100}\u{1173}\u{1105}\u{1175}\u{11B7} 1.png";
            assert_eq!(read, [apart, "/tmp/b.pdf"]);
        });
        holding(&[web], |board| assert_eq!(files(board), Ok(Vec::new())));
        let many: Vec<Id> = (0..51).map(|n| file(&format!("/tmp/{n}"))).collect();
        holding(&many, |board| {
            assert_eq!(files(board), Err(Error::Limit("files")));
        });
        holding(&many[..50], |board| {
            assert_eq!(files(board).unwrap().len(), 50);
        });
    });
}
