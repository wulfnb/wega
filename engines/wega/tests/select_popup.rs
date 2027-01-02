//! The list that opens on a `<select>`: what the user does with the pointer and the keys, and
//! what the page hears of it.
mod support;
use keyboard_types::{Code, Key, Location, Modifiers};
use wega_engine::events::{BlitzKeyEvent, KeyState};
use wega_engine::{Pointer, PointerKind, RenderingBackend, View};

const PAGE: &str = "<!doctype html><style>body{margin:0}select{position:absolute;left:10px;top:10px;width:120px;height:20px;font-size:16px}</style>
<select id=s><option>Ant<option disabled>Bee<optgroup label=Big><option value=cow>Cow<option>Cat</optgroup></select>
<div id=under style='position:absolute;top:30px;width:300px;height:200px'></div>
<script>
  log = [];
  for (const type of ['input', 'change', 'mousedown', 'click']) document.addEventListener(type, (e) => log.push(type + ' ' + e.target.id));
</script>";

fn open(html: &'static str) -> (support::Server, View) {
    let server = support::Server::new(move |_| support::Reply::html(html));
    let engine = support::engine();
    let mut view = support::open(&engine, &server.url("localhost", "/page"));
    view.set_rendering_backend(RenderingBackend::WegaNative);
    view.paint(400, 300, 1.0, 1.0, false).unwrap();
    (server, view)
}
fn press(view: &mut View, x: f32, y: f32) {
    view.click(x, y);
}
fn key(view: &mut View, name: &str, code: Code) {
    let key = name.parse();
    view.key(BlitzKeyEvent {
        key: key.unwrap_or_else(|_| Key::Character(name.into())),
        code,
        text: None,
        state: KeyState::Pressed,
        location: Location::Standard,
        modifiers: Modifiers::empty(),
        is_auto_repeating: false,
        is_composing: false,
    });
}
fn pixel(view: &mut View, x: usize, y: usize) -> [u8; 3] {
    let frame = view.paint(400, 300, 1.0, 1.0, false).unwrap();
    let at = (y * 400 + x) * 4;
    frame.rgba[at..at + 3].try_into().unwrap()
}
fn state(view: &mut View) -> String {
    let state = view.evaluate_json("[document.querySelector('#s').value, log.splice(0)]");
    state.unwrap().replace('"', "'")
}
const CHOSEN: [u8; 3] = [0x1a, 0x5f, 0xb4];

// Lines of 24 px from y = 30: Ant, Bee (disabled), the title Big, Cow, Cat.
#[test]
fn the_pointer_opens_the_list_and_chooses() {
    let (_server, mut view) = open(PAGE);
    assert_eq!(pixel(&mut view, 120, 40), [255; 3]);
    press(&mut view, 20.0, 20.0);
    assert_eq!(
        pixel(&mut view, 120, 40),
        CHOSEN,
        "the chosen option is marked"
    );
    assert_eq!(state(&mut view), "['Ant',['mousedown s','click s']]");
    view.pointer(Pointer::new(PointerKind::Move, 20.0, 110.0));
    assert_eq!(pixel(&mut view, 120, 40), [255; 3]);
    assert_eq!(
        pixel(&mut view, 120, 110),
        CHOSEN,
        "the option under the pointer"
    );
    press(&mut view, 20.0, 65.0);
    assert_eq!(state(&mut view), "['Ant',[]]", "a disabled option stays");
    press(&mut view, 20.0, 110.0);
    assert_eq!(state(&mut view), "['cow',['input s','change s']]");
    assert_eq!(pixel(&mut view, 120, 110), [255; 3], "closed");
    press(&mut view, 20.0, 110.0);
    assert_eq!(
        state(&mut view),
        "['cow',['mousedown under','click under']]"
    );
}

#[test]
fn a_press_elsewhere_only_closes_the_list() {
    let (_server, mut view) = open(PAGE);
    press(&mut view, 20.0, 20.0);
    state(&mut view);
    press(&mut view, 250.0, 200.0);
    assert_eq!(state(&mut view), "['Ant',[]]");
    press(&mut view, 250.0, 200.0);
    assert_eq!(
        state(&mut view),
        "['Ant',['mousedown under','click under']]"
    );
}

#[test]
fn keys_choose_with_and_without_the_list() {
    let (_server, mut view) = open(PAGE);
    view.evaluate("document.querySelector('#s').focus()")
        .unwrap();
    key(&mut view, "ArrowDown", Code::ArrowDown);
    assert_eq!(
        state(&mut view),
        "['cow',['input s','change s']]",
        "past the disabled one"
    );
    key(&mut view, "a", Code::KeyA);
    assert_eq!(state(&mut view), "['Ant',['input s','change s']]");
    key(&mut view, " ", Code::Space);
    key(&mut view, "End", Code::End);
    assert_eq!(state(&mut view), "['Ant',[]]", "only marked");
    assert_eq!(pixel(&mut view, 120, 135), CHOSEN);
    key(&mut view, "Escape", Code::Escape);
    assert_eq!(state(&mut view), "['Ant',[]]");
    key(&mut view, " ", Code::Space);
    key(&mut view, "End", Code::End);
    key(&mut view, "Enter", Code::Enter);
    assert_eq!(state(&mut view), "['Cat',['input s','change s']]");
}

#[test]
fn a_page_may_open_its_own_list() {
    let (_server, mut view) = open(PAGE);
    view.evaluate(
        "document.querySelector('#s').addEventListener('mousedown', (e) => e.preventDefault())",
    )
    .unwrap();
    press(&mut view, 20.0, 20.0);
    assert_eq!(pixel(&mut view, 120, 40), [255; 3]);
    // A list that the page removes does not stay open.
    let (_server, mut view) = open(PAGE);
    press(&mut view, 20.0, 20.0);
    view.evaluate("document.querySelector('#s').remove()")
        .unwrap();
    assert_eq!(pixel(&mut view, 120, 40), [255; 3]);
}
