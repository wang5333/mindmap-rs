#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! 桌面端的行为测试：不开真实窗口，用 egui_kittest 送入键盘和鼠标事件，
//! 再检查引擎里的文档。界面只是命令的另一个入口，所以断言都落在文档上。

use eframe::egui::{self, Key, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use mm_desktop::{Action, App, Dialogs};
use mm_model::Document;
use mm_session::Session;
use std::path::PathBuf;
use std::sync::Arc;

/// 不弹窗的文件对话框：按预先给定的路径回答。
#[derive(Default)]
struct FakeDialogs {
    open: Option<PathBuf>,
    save: Option<PathBuf>,
}

impl Dialogs for FakeDialogs {
    fn open(&mut self) -> Option<PathBuf> {
        self.open.clone()
    }

    fn save(&mut self, _: &str, _: &str) -> Option<PathBuf> {
        self.save.clone()
    }
}

fn harness_with(app: App) -> Harness<'static, App> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .with_step_dt(1.0 / 60.0)
        .with_theme(egui::Theme::Light)
        .with_context_setup(|ctx| {
            ctx.set_theme(egui::Theme::Light);
            ctx.add_font_provider(Arc::new(
                egui_system_font_provider::SystemFontProvider::new(),
            ));
        })
        .build_ui_state(|ui, app: &mut App| app.ui(ui), app);
    harness.run();
    harness
}

fn harness() -> Harness<'static, App> {
    harness_with(App::new(
        Session::blank_seeded(7),
        Box::new(FakeDialogs::default()),
    ))
}

fn doc<'a>(harness: &'a Harness<'_, App>) -> &'a Document {
    harness.state().session().doc()
}

fn root_id(harness: &Harness<'_, App>) -> String {
    let doc = doc(harness);
    let root = doc.sheets()[harness.state().sheet()].root;
    doc.topic(root).unwrap().id.clone()
}

/// 当前画布上各主题的标题，按文档顺序。
fn titles(harness: &Harness<'_, App>) -> Vec<String> {
    let doc = doc(harness);
    let root = doc.sheets()[harness.state().sheet()].root;
    doc.walk(root)
        .map(|key| doc.topic(key).unwrap().title_str().to_string())
        .collect()
}

fn id_by_title(harness: &Harness<'_, App>, title: &str) -> String {
    let doc = doc(harness);
    doc.sheets()
        .iter()
        .flat_map(|sheet| doc.walk(sheet.root))
        .map(|key| doc.topic(key).unwrap())
        .find(|topic| topic.title_str() == title)
        .unwrap_or_else(|| panic!("没有标题为 {title} 的主题"))
        .id
        .clone()
}

fn children_of(harness: &Harness<'_, App>, title: &str) -> Vec<String> {
    let doc = doc(harness);
    let key = doc.find(&id_by_title(harness, title)).unwrap();
    doc.topic(key)
        .unwrap()
        .children()
        .iter()
        .map(|k| doc.topic(*k).unwrap().title_str().to_string())
        .collect()
}

fn type_text(harness: &mut Harness<'_, App>, text: &str) {
    harness.event(egui::Event::Text(text.to_string()));
    harness.run();
}

fn press(harness: &mut Harness<'_, App>, key: Key) {
    harness.key_press(key);
    harness.run();
}

fn press_with(harness: &mut Harness<'_, App>, modifiers: Modifiers, key: Key) {
    harness.key_press_modifiers(modifiers, key);
    harness.run();
}

fn pointer(harness: &mut Harness<'_, App>, pos: Pos2, pressed: bool) {
    harness.event(egui::Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
}

fn click_at(harness: &mut Harness<'_, App>, pos: Pos2) {
    harness.hover_at(pos);
    pointer(harness, pos, true);
    harness.run();
    pointer(harness, pos, false);
    harness.run();
}

fn center_of(harness: &Harness<'_, App>, title: &str) -> Pos2 {
    let id = id_by_title(harness, title);
    harness
        .state()
        .topic_screen_rect(&id)
        .unwrap_or_else(|| panic!("{title} 不在画面上"))
        .center()
}

/// 用键盘建一棵树：中心主题下 A、B，A 下 A1。结束时选中 B。
fn build_small_tree(harness: &mut Harness<'_, App>) {
    let root = root_id(harness);
    harness.state_mut().select(Some(&root));
    for (key, title) in [(Key::Tab, "A"), (Key::Tab, "A1")] {
        press(harness, key);
        type_text(harness, title);
        press(harness, Key::Enter);
    }
    let a = id_by_title(harness, "A");
    harness.state_mut().select(Some(&a));
    press(harness, Key::Enter);
    type_text(harness, "B");
    press(harness, Key::Enter);
    harness.run();
}

#[test]
fn tab_inserts_a_child_and_typing_names_it() {
    let mut harness = harness();
    let root = root_id(&harness);
    harness.state_mut().select(Some(&root));

    press(&mut harness, Key::Tab);
    assert!(harness.state().is_editing(), "新主题应直接进入编辑");
    type_text(&mut harness, "第一个分支");
    press(&mut harness, Key::Enter);

    assert!(!harness.state().is_editing());
    assert_eq!(titles(&harness), ["中心主题", "第一个分支"]);
    assert_eq!(
        harness.state().selected(),
        Some(id_by_title(&harness, "第一个分支").as_str())
    );
}

#[test]
fn enter_inserts_a_sibling_after_and_shift_enter_before() {
    let mut harness = harness();
    build_small_tree(&mut harness);
    assert_eq!(children_of(&harness, "中心主题"), ["A", "B"]);

    let a = id_by_title(&harness, "A");
    harness.state_mut().select(Some(&a));
    press_with(&mut harness, Modifiers::SHIFT, Key::Enter);
    type_text(&mut harness, "A 之前");
    press(&mut harness, Key::Enter);

    assert_eq!(children_of(&harness, "中心主题"), ["A 之前", "A", "B"]);
}

#[test]
fn escape_discards_the_title_being_typed() {
    let mut harness = harness();
    build_small_tree(&mut harness);
    let a = id_by_title(&harness, "A");
    harness.state_mut().select(Some(&a));

    press(&mut harness, Key::F2);
    assert!(harness.state().is_editing());
    type_text(&mut harness, "不要这个");
    press(&mut harness, Key::Escape);

    assert!(!harness.state().is_editing());
    assert_eq!(children_of(&harness, "中心主题"), ["A", "B"]);
}

#[test]
fn undo_and_redo_shortcuts_walk_the_history() {
    let mut harness = harness();
    build_small_tree(&mut harness);
    let before = titles(&harness);

    let b = id_by_title(&harness, "B");
    harness.state_mut().select(Some(&b));
    press(&mut harness, Key::Delete);
    assert_eq!(children_of(&harness, "中心主题"), ["A"]);
    assert_eq!(
        harness.state().selected(),
        Some(id_by_title(&harness, "A").as_str()),
        "删除后应选中相邻的主题"
    );

    press_with(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(titles(&harness), before);
    press_with(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    assert_eq!(children_of(&harness, "中心主题"), ["A"]);
}

#[test]
fn clicking_selects_and_double_clicking_edits() {
    let mut harness = harness();
    build_small_tree(&mut harness);
    harness.state_mut().select(None);
    harness.run();

    let at = center_of(&harness, "A");
    click_at(&mut harness, at);
    assert_eq!(
        harness.state().selected(),
        Some(id_by_title(&harness, "A").as_str())
    );
    assert!(!harness.state().is_editing());

    // 两次点击要挨得够近才算双击，所以一帧一帧地走。
    for pressed in [true, false, true, false] {
        pointer(&mut harness, at, pressed);
        harness.step();
    }
    harness.run();
    assert!(harness.state().is_editing(), "双击应进入编辑");
    press(&mut harness, Key::Escape);

    // 点空白处取消选中。
    click_at(&mut harness, Pos2::new(40.0, 120.0));
    assert_eq!(harness.state().selected(), None);
}

#[test]
fn dragging_a_topic_onto_another_reparents_it() {
    let mut harness = harness();
    build_small_tree(&mut harness);
    let (from, to) = (center_of(&harness, "B"), center_of(&harness, "A1"));

    harness.hover_at(from);
    pointer(&mut harness, from, true);
    harness.run();
    // 分几步移过去，和真实的拖动一样。
    for step in 1..=4 {
        harness.hover_at(from + (to - from) * (step as f32 / 4.0));
        harness.run();
    }
    pointer(&mut harness, to, false);
    harness.run();

    assert_eq!(children_of(&harness, "中心主题"), ["A"]);
    assert_eq!(children_of(&harness, "A1"), ["B"]);

    press_with(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(children_of(&harness, "中心主题"), ["A", "B"]);
}

#[test]
fn folding_hides_descendants_and_arrow_keys_follow_the_tree() {
    let mut harness = harness();
    build_small_tree(&mut harness);
    let a = id_by_title(&harness, "A");
    let a1 = id_by_title(&harness, "A1");
    harness.state_mut().select(Some(&a));
    harness.run();
    assert!(harness.state().topic_screen_rect(&a1).is_some());

    harness.state_mut().perform(Action::ToggleFold);
    harness.run();
    assert!(
        harness.state().topic_screen_rect(&a1).is_none(),
        "折叠后子主题不应再出现在画面上"
    );
    harness.state_mut().perform(Action::ToggleFold);
    harness.run();

    // 从中心主题向右进入 A，再向右进入 A1，然后原路向左回来。
    let root = root_id(&harness);
    harness.state_mut().select(Some(&root));
    for expected in [a.clone(), a1.clone()] {
        press(&mut harness, Key::ArrowRight);
        assert_eq!(harness.state().selected(), Some(expected.as_str()));
    }
    for expected in [a, root] {
        press(&mut harness, Key::ArrowLeft);
        assert_eq!(harness.state().selected(), Some(expected.as_str()));
    }
}

#[test]
fn unsaved_changes_are_not_dropped_without_asking() {
    let mut harness = harness();
    build_small_tree(&mut harness);
    assert!(harness.state().session().is_dirty());

    harness.state_mut().perform(Action::New);
    harness.run();
    assert_eq!(titles(&harness).len(), 4, "询问期间文档不能被换掉");

    harness.get_by_label("取消").click();
    harness.run();
    assert_eq!(titles(&harness).len(), 4);
    assert!(!harness.state().should_quit());

    assert!(
        !harness.state_mut().request_quit(),
        "有修改时不能直接关窗口"
    );
    harness.run();
    harness.get_by_label("不保存").click();
    harness.run();
    assert!(harness.state().should_quit());
}

#[test]
fn save_as_writes_a_file_that_reopens_with_the_same_content() {
    let dir = std::env::temp_dir().join(format!("mm-desktop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("界面保存.xmind");
    let _ = std::fs::remove_file(&path);

    let mut harness = harness_with(App::new(
        Session::blank_seeded(11),
        Box::new(FakeDialogs {
            open: None,
            save: Some(path.clone()),
        }),
    ));
    build_small_tree(&mut harness);
    press_with(&mut harness, Modifiers::COMMAND, Key::S);

    assert!(
        !harness.state().session().is_dirty(),
        "{:?}",
        harness.state().status()
    );
    assert_eq!(harness.state().window_title(), "界面保存.xmind");
    let reopened = Session::open(&path).unwrap();
    assert!(reopened.doc().content_eq(doc(&harness)));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_read_only_file_can_be_viewed_but_not_edited() {
    let sample = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/synthetic/legacy-xml-only.xmind");
    let mut harness = harness();
    harness.state_mut().perform(Action::OpenPath(sample));
    harness.run();
    assert!(
        harness.state().status().is_some_and(|s| s.contains("只读")),
        "{:?}",
        harness.state().status()
    );

    harness.state_mut().perform(Action::AddChild);
    harness.run();
    assert!(!harness.state().is_editing());
    assert!(!harness.state().session().is_dirty());
}

#[test]
fn sheets_can_be_added_switched_and_removed() {
    let mut harness = harness();
    harness.get_by_label("＋").click();
    harness.run();
    assert_eq!(doc(&harness).sheets().len(), 2);
    assert_eq!(harness.state().sheet(), 1);

    harness.get_by_label("画布 1").click();
    harness.run();
    assert_eq!(harness.state().sheet(), 0);

    harness.state_mut().perform(Action::RemoveSheet(1));
    harness.run();
    assert_eq!(doc(&harness).sheets().len(), 1);
    press_with(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(doc(&harness).sheets().len(), 2);
}

/// 把界面渲染成图片存到 tmp/，供人查看。没有可用显卡时跳过。
#[test]
fn renders_a_screenshot_for_review() {
    let sample = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/重构路线.xmind");
    let mut harness = harness();
    harness.state_mut().perform(Action::OpenPath(sample));
    harness.run();
    harness.state_mut().perform(Action::FitScreen);
    harness.state_mut().perform(Action::ToggleOutline);
    harness.run();
    harness.run();
    if let Ok(image) = harness.render() {
        let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp/shots");
        std::fs::create_dir_all(&out).unwrap();
        image.save(out.join("desktop.png")).unwrap();
        // 画面不能是一片空白。
        let first = *image.get_pixel(0, 0);
        assert!(image.pixels().any(|pixel| *pixel != first));
    }
}

#[test]
fn an_agent_edits_the_open_window_and_the_user_can_undo_it() {
    use mm_agent::Host;
    use mm_agent::bridge::{Bridge, RemoteHost};

    let mut harness = harness();
    let bridge = Bridge::listen(|| {}).unwrap();
    let endpoint = bridge.endpoint().clone();
    harness.state_mut().attach_agent(bridge);
    let root = root_id(&harness);
    let before = doc(&harness).live_count();

    // Agent 在另一个线程里发命令，窗口在自己的帧里执行。
    let agent = std::thread::spawn(move || {
        let mut host = RemoteHost::connect(&endpoint).unwrap();
        let args = serde_json::json!({"parent": root, "title": "Agent 加的主题"});
        host.run("topic.addChild", args.as_object().unwrap())
    });
    while !agent.is_finished() {
        harness.step();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let added = agent.join().unwrap().expect("命令应该成功");
    harness.run();

    assert_eq!(doc(&harness).live_count(), before + 1);
    let id = added["id"].as_str().expect("返回新主题的 ID");
    assert!(
        harness.state().topic_screen_rect(id).is_some(),
        "新主题已经画在窗口里"
    );
    assert!(
        harness
            .state()
            .status()
            .unwrap_or_default()
            .contains("topic.addChild")
    );

    harness.state_mut().perform(Action::Undo);
    harness.run();
    assert_eq!(
        doc(&harness).live_count(),
        before,
        "用户能撤销 Agent 的修改"
    );
}
