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

/// 新主题带着默认标题进入编辑：什么都不输入就确认，默认标题要留下；
/// 输入框从空开始，打的字不能接在默认标题后面。
#[test]
fn a_new_topic_keeps_its_default_title_unless_something_is_typed() {
    let mut harness = harness();
    let root = root_id(&harness);
    harness.state_mut().select(Some(&root));

    press(&mut harness, Key::Tab);
    assert!(harness.state().is_editing());
    press(&mut harness, Key::Enter);
    assert!(!harness.state().is_editing());
    assert_eq!(titles(&harness), ["中心主题", "分支主题 1"]);

    harness.state_mut().select(Some(&root));
    press(&mut harness, Key::Tab);
    type_text(&mut harness, "乙");
    press(&mut harness, Key::Enter);
    assert_eq!(titles(&harness), ["中心主题", "分支主题 1", "乙"]);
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

// ---- 格式面板、菜单、图标、从系统打开文件 ----

/// 主题自身样式里的一个键。
fn own_style(harness: &Harness<'_, App>, title: &str, prop: &str) -> Option<String> {
    let doc = doc(harness);
    let key = doc.find(&id_by_title(harness, title)).unwrap();
    doc.topic(key)
        .unwrap()
        .extra
        .get("style")?
        .get("properties")?
        .get(prop)?
        .as_str()
        .map(str::to_string)
}

fn structure_of(harness: &Harness<'_, App>, title: &str) -> Option<String> {
    let doc = doc(harness);
    let key = doc.find(&id_by_title(harness, title)).unwrap();
    doc.topic(key).unwrap().structure.clone()
}

/// 打开下拉框再点其中一项。
fn pick(harness: &mut Harness<'_, App>, combo: &str, option: &str) {
    harness.get_by_label(combo).click();
    harness.run();
    harness.get_by_label(option).click();
    harness.run();
}

#[test]
fn format_panel_styles_the_selected_topic_through_commands_and_each_click_undoes() {
    let mut harness = harness();
    build_small_tree(&mut harness);
    let a = id_by_title(&harness, "A");
    harness.state_mut().select(Some(&a));
    harness.run();
    assert!(harness.state().panel_open(), "格式面板默认展开");

    // 每个控件对应的命令：style.fillColor、style.borderColor、text.color、
    // text.bold、text.italic、text.fontSize、style.shape、style.branchShape、
    // style.branchPattern、structure.set、structure.followParent。
    harness.get_by_label("填充颜色 #C0392B").click();
    harness.run();
    assert_eq!(
        own_style(&harness, "A", "svg:fill").as_deref(),
        Some("#C0392B")
    );
    harness.get_by_label("边框颜色：无").click();
    harness.run();
    assert_eq!(
        own_style(&harness, "A", "border-line-color").as_deref(),
        Some("none")
    );
    harness.get_by_label("文字颜色 #2670B8").click();
    harness.run();
    assert_eq!(
        own_style(&harness, "A", "fo:color").as_deref(),
        Some("#2670B8")
    );
    harness.get_by_label("粗体").click();
    harness.run();
    assert_eq!(
        own_style(&harness, "A", "fo:font-weight").as_deref(),
        Some("bold")
    );
    harness.get_by_label("斜体").click();
    harness.run();
    assert_eq!(
        own_style(&harness, "A", "fo:font-style").as_deref(),
        Some("italic")
    );
    pick(&mut harness, "字号", "24");
    assert_eq!(
        own_style(&harness, "A", "fo:font-size").as_deref(),
        Some("24pt")
    );
    pick(&mut harness, "形状", "椭圆");
    assert_eq!(
        own_style(&harness, "A", "shape-class").as_deref(),
        Some("org.xmind.topicShape.ellipse")
    );
    pick(&mut harness, "线形", "曲线（curve）");
    assert_eq!(
        own_style(&harness, "A", "line-class").as_deref(),
        Some("org.xmind.branchConnection.curve")
    );
    pick(&mut harness, "线样式", "虚线");
    assert_eq!(
        own_style(&harness, "A", "line-pattern").as_deref(),
        Some("dash")
    );
    pick(&mut harness, "结构", "逻辑图（向右）");
    assert_eq!(
        structure_of(&harness, "A").as_deref(),
        Some("org.xmind.ui.logic.right")
    );
    pick(&mut harness, "结构", "跟随上级");
    assert_eq!(structure_of(&harness, "A"), None);

    // 一次点击一步撤销：撤 11 步回到没有样式。
    for _ in 0..11 {
        press_with(&mut harness, Modifiers::COMMAND, Key::Z);
    }
    let doc = doc(&harness);
    let key = doc.find(&a).unwrap();
    assert_eq!(doc.topic(key).unwrap().extra.get("style"), None);
    assert_eq!(doc.topic(key).unwrap().structure, None);
    assert!(harness.state().session().can_redo());
}

#[test]
fn without_a_selection_the_panel_edits_the_canvas_and_can_be_collapsed() {
    let mut harness = harness();
    harness.state_mut().select(None);
    harness.run();
    let structure_before = structure_of(&harness, "中心主题");

    harness.get_by_label("背景颜色 #FFF3BF").click();
    harness.run();
    let sheet = &doc(&harness).sheets()[0];
    assert!(
        serde_json::to_string(&sheet.extra)
            .unwrap()
            .contains("#FFF3BF"),
        "map.background 写进了画布"
    );
    pick(&mut harness, "画布结构", "组织结构图（向下）");
    assert_eq!(
        structure_of(&harness, "中心主题").as_deref(),
        Some("org.xmind.ui.org-chart.down"),
        "画布结构就是中心主题的 structure.set"
    );
    press_with(&mut harness, Modifiers::COMMAND, Key::Z);
    press_with(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(structure_of(&harness, "中心主题"), structure_before);
    assert!(
        !serde_json::to_string(&doc(&harness).sheets()[0].extra)
            .unwrap()
            .contains("#FFF3BF")
    );

    // 收起：点 ▶；再用 ⌘] 展开。
    harness.get_by_label("▶").click();
    harness.run();
    assert!(!harness.state().panel_open());
    assert!(harness.query_by_label("背景颜色 #FFF3BF").is_none());
    press_with(&mut harness, Modifiers::COMMAND, Key::CloseBracket);
    assert!(harness.state().panel_open());
}

#[test]
fn a_read_only_file_shows_the_panel_but_does_not_change() {
    let sample = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/synthetic/legacy-xml-only.xmind");
    let mut harness = harness();
    harness.state_mut().perform(Action::OpenPath(sample));
    harness.run();
    let before = harness.state().session().doc().revision();
    harness.get_by_label("背景颜色 #FFF3BF").click();
    harness.run();
    assert_eq!(harness.state().session().doc().revision(), before);
}

#[test]
fn every_menu_item_maps_to_a_registered_command_or_a_window_action() {
    let harness = harness();
    let menus = harness.state().menus();
    let titles: Vec<&str> = menus.iter().map(|m| m.title).collect();
    assert_eq!(titles, ["文件", "编辑", "插入", "格式", "视图", "画布"]);
    let window_only = [
        Action::ZoomIn,
        Action::ZoomOut,
        Action::ZoomReset,
        Action::FitScreen,
        Action::ToggleOutline,
        Action::TogglePanel,
        // W8：专区创建工具是纯窗口交互（激活画布拖拽手势），同缩放类一样不进引擎。
        Action::ZoneTool,
    ];
    let mut shortcuts = Vec::new();
    for menu in &menus {
        for entry in menu.entries() {
            match entry.action.command() {
                Some(id) => assert!(
                    mm_session::commands::find(id).is_some(),
                    "{} 用的命令 {id} 没有登记",
                    entry.label
                ),
                None => assert!(
                    window_only.contains(&entry.action),
                    "{} 既不是命令也不是窗口动作",
                    entry.label
                ),
            }
            if let Some(shortcut) = entry.shortcut
                && entry.action != Action::TogglePanel
            {
                assert!(
                    !shortcuts.contains(&shortcut),
                    "{} 的快捷键和别的菜单项重复",
                    entry.label
                );
                shortcuts.push(shortcut);
            }
        }
    }
    // 菜单上的命令覆盖到了这些：
    let commands: Vec<&str> = menus
        .iter()
        .flat_map(|m| m.entries())
        .filter_map(|e| e.action.command())
        .collect();
    for id in [
        "file.new",
        "file.open",
        "file.save",
        "file.saveAs",
        "file.export.svg",
        "export.markdown",
        "export.opml",
        "edit.undo",
        "edit.redo",
        "edit.duplicate",
        "edit.deleteSingleTopic",
        "topic.addChild",
        "topic.addSibling",
        "topic.addParent",
        "topic.moveUp",
        "topic.moveDown",
        "topic.moveLeft",
        "topic.moveRight",
        "text.bold",
        "text.italic",
        "text.underline",
        "edit.copyStyle",
        "edit.pasteStyle",
        "style.updateSameLevel",
        "style.updateSameType",
        "style.updateSubtopics",
        "edit.resetStyle",
        "view.toggleFoldAll",
        "sheet.add",
    ] {
        assert!(commands.contains(&id), "菜单里没有 {id}");
    }
}

#[test]
fn menu_shortcuts_run_their_commands_and_leave_text_editing_alone() {
    let mut harness = harness();
    build_small_tree(&mut harness);
    let b = id_by_title(&harness, "B");
    harness.state_mut().select(Some(&b));
    harness.run();

    // ⌘D：edit.duplicate。
    press_with(&mut harness, Modifiers::COMMAND, Key::D);
    assert_eq!(children_of(&harness, "中心主题"), ["A", "B", "B"]);
    // ⌘B：text.bold。
    press_with(&mut harness, Modifiers::COMMAND, Key::B);
    let selected = harness.state().selected().unwrap().to_string();
    let d = doc(&harness);
    let key = d.find(&selected).unwrap();
    assert!(d.topic(key).unwrap().extra.contains_key("style"));
    // ⌘↩：topic.addParent，新主题直接进入编辑。
    press_with(&mut harness, Modifiers::COMMAND, Key::Enter);
    assert!(harness.state().is_editing());
    assert!(harness.state().is_typing() || harness.state().is_editing());
    // 编辑中按 ⌘D 不应该复制主题：这类菜单项在输入框里让出按键。
    let before = doc(&harness).live_count();
    press_with(&mut harness, Modifiers::COMMAND, Key::D);
    assert_eq!(doc(&harness).live_count(), before);
    press(&mut harness, Key::Escape);
}

#[test]
fn the_in_window_menu_bar_runs_the_same_actions() {
    let mut harness = harness();
    build_small_tree(&mut harness);
    let a1 = id_by_title(&harness, "A1");
    harness.state_mut().select(Some(&a1));
    harness.run();
    // 插入 → 上级主题：topic.addParent。
    harness.get_by_label("插入").click();
    harness.run();
    harness.get_by_label_contains("上级主题").click();
    harness.run();
    type_text(&mut harness, "新上级");
    press(&mut harness, Key::Enter);
    assert_eq!(children_of(&harness, "A"), ["新上级"]);
    assert_eq!(children_of(&harness, "新上级"), ["A1"]);
}

#[test]
fn the_app_icon_is_a_square_picture_with_transparent_corners() {
    let icon = mm_desktop::app_icon().expect("图标位图能解开");
    assert_eq!(icon.width, icon.height);
    assert!(icon.width >= 128);
    let alpha = |x: u32, y: u32| icon.rgba[((y * icon.width + x) * 4 + 3) as usize];
    assert_eq!(alpha(0, 0), 0, "四角透明，系统才会按圆角方块显示");
    assert_eq!(alpha(icon.width / 2, icon.height / 2), 255);
}

#[test]
fn a_file_handed_over_by_the_system_is_opened_with_file_open() {
    use std::ffi::OsString;
    let args = |list: &[&str]| list.iter().map(OsString::from).collect::<Vec<_>>();
    assert_eq!(mm_desktop::file_from_args(args(&["mindmap"])), None);
    assert_eq!(
        mm_desktop::file_from_args(args(&["mindmap", "-psn_0_12345", "/tmp/a.xmind"])),
        Some(PathBuf::from("/tmp/a.xmind"))
    );
    assert_eq!(
        mm_desktop::file_from_args(args(&[
            "mindmap",
            "file:///tmp/%E5%AF%BC%20%E5%9B%BE.xmind"
        ])),
        Some(PathBuf::from("/tmp/导 图.xmind"))
    );

    // 启动参数里的文件走 file.open 打开。
    let sample = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/重构路线.xmind");
    let path = mm_desktop::file_from_args(vec![
        OsString::from("mindmap"),
        sample.clone().into_os_string(),
    ])
    .unwrap();
    let mut harness = harness();
    harness.state_mut().perform(Action::OpenPath(path));
    harness.run();
    assert_eq!(harness.state().session().path(), Some(sample.as_path()));
    assert_eq!(harness.state().window_title(), "重构路线.xmind");
}

#[test]
fn find_replace_selects_an_occurrence_and_undoes_replace_all_in_one_step() {
    let mut h = harness();
    build_small_tree(&mut h);
    press_with(&mut h, Modifiers::COMMAND, Key::F);
    type_text(&mut h, "a");
    press(&mut h, Key::Enter);
    assert_eq!(h.state().selected(), Some(id_by_title(&h, "A").as_str()));
    h.get_by_label("下一个").click();
    h.run();
    assert_eq!(h.state().selected(), Some(id_by_title(&h, "A1").as_str()));
    h.get_by_label("换成").click();
    h.run();
    type_text(&mut h, "乙");
    h.get_by_label("替换").click();
    h.run();
    assert_eq!(titles(&h), ["中心主题", "A", "乙1", "B"]);
    h.state_mut().perform(Action::Undo);
    h.run();
    h.get_by_label("全部替换").click();
    h.run();
    assert_eq!(titles(&h), ["中心主题", "乙", "乙1", "B"]);
    h.state_mut().perform(Action::Undo);
    h.run();
    assert_eq!(titles(&h), ["中心主题", "A", "A1", "B"]);
}

#[test]
fn find_replace_advances_past_inserted_matches_and_invalidates_stale_hits() {
    let mut h = harness();
    build_small_tree(&mut h);
    let a1 = id_by_title(&h, "A1");
    press_with(&mut h, Modifiers::COMMAND, Key::F);
    type_text(&mut h, "A");
    press(&mut h, Key::Enter);
    h.get_by_label("换成").click();
    h.run();
    type_text(&mut h, "AA");
    h.get_by_label("替换").click();
    h.run();
    assert_eq!(titles(&h), ["中心主题", "AA", "A1", "B"]);
    assert_eq!(h.state().selected(), Some(a1.as_str()));
    // 撤销后结果序号已变，不能再按旧序号执行单次替换。
    h.state_mut().perform(Action::Undo);
    h.run();
    h.get_by_label("替换").click();
    h.run();
    assert_eq!(titles(&h), ["中心主题", "A", "A1", "B"]);
    h.get_by_label("精确匹配").click();
    h.run();
    h.get_by_label("全部替换").click();
    h.run();
    assert_eq!(titles(&h), ["中心主题", "AA", "A1", "B"]);
}

#[test]
fn central_shortcut_recenters_on_the_active_sheet_and_preserves_zoom() {
    let mut h = harness();
    h.state_mut().perform(Action::AddSheet);
    build_small_tree(&mut h);
    h.state_mut().perform(Action::ZoomIn);
    h.run();
    let zoom = h.state().view().zoom;
    let root = root_id(&h);
    let before = doc(&h).revision();
    press_with(&mut h, Modifiers::COMMAND, Key::R);
    assert_eq!(h.state().selected(), Some(root.as_str()));
    assert_eq!(h.state().view().zoom, zoom);
    assert_eq!(doc(&h).revision(), before);
    let result = h
        .state_mut()
        .run_for_agent(
            "edit.goToCentral",
            serde_json::json!({"sheet":0}).as_object().unwrap(),
        )
        .unwrap();
    assert_eq!(h.state().sheet(), 0);
    assert_eq!(h.state().selected(), result["rootTopic"].as_str());
}

#[test]
fn sheet_prev_shortcut_and_agent_start_from_current_sheet() {
    let mut h = harness();
    for _ in 0..2 {
        h.state_mut().perform(Action::AddSheet);
    }

    let root = root_id(&h);
    h.state_mut().select(Some(&root));
    h.run();
    let open = h.state().panel_open();
    press_with(
        &mut h,
        Modifiers::COMMAND | Modifiers::SHIFT,
        Key::OpenBracket,
    );
    assert_eq!(h.state().sheet(), 1);
    assert_eq!(h.state().selected(), None);
    assert_eq!(h.state().panel_open(), open);
    let args = mm_session::Args::new();
    h.state_mut().run_for_agent("sheet.prev", &args).unwrap();
    assert_eq!(h.state().sheet(), 0);
    assert_eq!(
        h.state_mut().run_for_agent("sheet.prev", &args).unwrap()["moved"],
        false
    );
}

#[test]
fn sheet_next_shortcut_and_agent_start_from_current_sheet() {
    let mut h = harness();
    for _ in 0..2 {
        h.state_mut().perform(Action::AddSheet);
    }
    h.state_mut().perform(Action::SwitchSheet(0));
    let root = root_id(&h);
    h.state_mut().select(Some(&root));
    h.run();
    let open = h.state().panel_open();
    press_with(
        &mut h,
        Modifiers::COMMAND | Modifiers::SHIFT,
        Key::CloseBracket,
    );
    assert_eq!(h.state().sheet(), 1);
    assert_eq!(h.state().selected(), None);
    assert_eq!(h.state().panel_open(), open);
    let args = mm_session::Args::new();
    h.state_mut().run_for_agent("sheet.next", &args).unwrap();
    assert_eq!(h.state().sheet(), 2);
    assert_eq!(
        h.state_mut().run_for_agent("sheet.next", &args).unwrap()["moved"],
        false
    );
}

#[test]
fn visible_counts_refresh_on_edit_and_sheet_switch() {
    let mut h = harness();
    h.state_mut().perform(Action::ToggleCounts);
    h.run();
    h.get_by_label("1 个主题 · 4 字 · 4 字符");
    build_small_tree(&mut h);
    h.get_by_label("4 个主题 · 7 字 · 8 字符");
    h.state_mut().perform(Action::AddSheet);
    h.run();
    h.get_by_label("1 个主题 · 4 字 · 4 字符").click();
    h.run();
    h.get_by_label("可见 1 个主题");
}

#[test]
fn label_highlight_updates_after_edits_and_can_be_cleared() {
    let mut h = harness();
    build_small_tree(&mut h);
    let a = id_by_title(&h, "A");
    let b = id_by_title(&h, "B");
    for id in [&a, &b] {
        h.state_mut()
            .run_for_agent(
                "insert.label",
                serde_json::json!({"topic":id,"label":"待验"})
                    .as_object()
                    .unwrap(),
            )
            .unwrap();
    }
    h.state_mut().select(Some(&a));
    h.run();
    let rev = doc(&h).revision();
    h.get_by_label("高亮标签 · 待验").click();
    h.run();
    h.get_by_label("匹配 2 个主题");
    assert_eq!(doc(&h).revision(), rev);
    h.state_mut().perform(Action::Undo);
    h.run();
    h.get_by_label("匹配 1 个主题");
    h.get_by_label("取消高亮").click();
    h.run();
    assert!(h.query_by_label("取消高亮").is_none());
}

#[test]
fn marker_highlight_refreshes_after_undo() {
    let mut h = harness();
    build_small_tree(&mut h);
    let a = id_by_title(&h, "A");
    h.state_mut()
        .run_for_agent(
            "insert.marker",
            serde_json::json!({"topic":a,"marker":"priority-1"})
                .as_object()
                .unwrap(),
        )
        .unwrap();
    h.state_mut().select(Some(&a));
    h.run();
    h.get_by_label("高亮标记 · priority-1").click();
    h.run();
    h.get_by_label("匹配 1 个主题");
    h.state_mut().perform(Action::Undo);
    h.run();
    h.get_by_label("匹配 0 个主题");
    h.get_by_label("取消高亮").click();
    h.run();
    assert!(h.query_by_label("取消高亮").is_none());
}

fn attachment_sample() -> Session {
    Session::open(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/xmindparser-zen-attachment-callout.xmind"),
    )
    .unwrap()
}

#[test]
fn save_attachment_from_desktop_includes_empty_files() {
    let path = std::env::temp_dir().join(format!(
        "mm-empty-{}-{:?}.txt",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut app = App::new(
        attachment_sample(),
        Box::new(FakeDialogs {
            save: Some(path.clone()),
            ..Default::default()
        }),
    );
    app.select(Some("2ba4c9fa-5bb4-4715-985f-d8316e1c6b55"));
    app.perform(Action::SaveAttachment);
    assert_eq!(std::fs::read(path).unwrap(), b"");
    assert!(!app.session().is_dirty());
}

#[test]
fn save_topic_image_from_desktop_keeps_original_png() {
    let session = attachment_sample();
    let id = "a5ffd21b-2fda-4dd4-8a64-6490a9aaa46d";
    let doc = session.doc();
    let name = doc.topic(doc.find(id).unwrap()).unwrap().extra["image"]["src"]
        .as_str()
        .unwrap()
        .strip_prefix("xap:")
        .unwrap();
    let original = session.package().entry_bytes(name).unwrap().unwrap();
    assert!(original.starts_with(b"\x89PNG"));
    let path = std::env::temp_dir().join(format!(
        "mm-image-{}-{}.png",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut app = App::new(
        session,
        Box::new(FakeDialogs {
            save: Some(path.clone()),
            ..Default::default()
        }),
    );
    app.select(Some(id));
    app.perform(Action::SaveTopicImage);
    assert_eq!(std::fs::read(path).unwrap(), original);
    assert!(!app.session().is_dirty());
}

#[test]
fn remove_attachment_on_real_topic_can_be_undone() {
    let mut app = App::new(attachment_sample(), Box::new(FakeDialogs::default()));
    let id = "2ba4c9fa-5bb4-4715-985f-d8316e1c6b55";
    app.select(Some(id));
    let before = app.session().doc().clone();
    app.perform(Action::RemoveAttachment);
    let doc = app.session().doc();
    assert!(
        !doc.topic(doc.find(id).unwrap())
            .unwrap()
            .extra
            .contains_key("href")
    );
    app.perform(Action::Undo);
    assert!(app.session().doc().content_eq(&before));
}

#[test]
fn duplicate_sheet_from_another_tab_and_from_agent_tracks_current_sheet() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::AddSheet);
    let old = doc(&h).sheets()[1].id.clone();
    let root = doc(&h).topic(doc(&h).sheets()[1].root).unwrap().id.clone();
    h.state_mut().select(Some(&root));
    h.state_mut().perform(Action::DuplicateSheet(0));
    h.run();
    assert_eq!(h.state().sheet(), 1);
    assert_eq!(h.state().selected(), None);
    assert_eq!(doc(&h).sheets()[2].id, old);
    assert_eq!(
        doc(&h).walk(doc(&h).sheets()[1].root).count(),
        doc(&h).walk(doc(&h).sheets()[0].root).count()
    );
    h.state_mut().perform(Action::Undo);
    assert_eq!(h.state().sheet(), 0);
    assert_eq!(doc(&h).sheets()[1].id, old);
    h.state_mut().perform(Action::SwitchSheet(1));
    let result = h
        .state_mut()
        .run_for_agent(
            "sheet.duplicate",
            serde_json::json!({"title":"新副本"}).as_object().unwrap(),
        )
        .unwrap();
    assert_eq!(result["sheetIndex"], 2);
    assert_eq!(h.state().sheet(), 2);
    assert_eq!(doc(&h).sheets()[2].title.as_deref(), Some("新副本"));
    h.state_mut()
        .run_for_agent("edit.undo", &mm_session::Args::new())
        .unwrap();
    assert_eq!(h.state().sheet(), 1);
}

#[test]
fn fit_map_requires_a_visible_current_layout() {
    let mut h = harness();
    h.run();
    h.state_mut().perform(Action::New);
    assert!(
        h.state_mut()
            .run_for_agent("view.fitMap", &Default::default())
            .is_err()
    );
    h.run();
    h.state_mut().perform(Action::Outliner);
    h.run();
    assert!(
        h.state_mut()
            .run_for_agent("view.fitMap", &Default::default())
            .is_err()
    );
    h.state_mut().perform(Action::FitScreen);
    h.state_mut().perform(Action::MindMap);
    h.run();
    assert_eq!(h.state().view().zoom, 1.0);
    h.state_mut()
        .run_for_agent("view.fitMap", &Default::default())
        .unwrap();
    assert!(h.state().view().zoom > 1.5);
}

#[test]
fn desktop_fit_screen_and_zoom_reset() {
    let mut h = harness();
    h.run();
    assert_eq!(Action::FitScreen.command(), Some("view.fitMap"));
    h.state_mut().perform(Action::FitScreen);
    h.run();
    let v = h.state().view();
    let b = h.state().layout().unwrap().bounds;
    let cx = b.x + b.w * 0.5;
    let cy = b.y + b.h * 0.5;
    assert!(v.zoom > 1.5);
    assert_eq!(v.pan, egui::Vec2::new(-cx * v.zoom, -cy * v.zoom));
    h.state_mut().perform(Action::ZoomReset);
    h.run();
    assert_eq!(h.state().view().zoom, 1.0);
    let r = h
        .state_mut()
        .run_for_agent("view.fitMap", &Default::default())
        .unwrap();
    assert_eq!(r["zoom"].as_f64().unwrap() as f32, v.zoom);
    assert_eq!(h.state().view(), v);
    assert!(!h.state().session().is_dirty());
}

#[test]
fn zoom_menu_and_agent_share_scale() {
    let mut h = harness();
    h.state_mut().perform(Action::ZoomIn);
    assert_eq!(h.state().view().zoom, 1.2);
    h.state_mut()
        .run_for_agent("view.zoomIn", &Default::default())
        .unwrap();
    assert_eq!(h.state().view().zoom, 1.44);
}

#[test]
fn zoom_out_shortcut_reverses_menu_zoom() {
    let mut h = harness();
    h.state_mut().perform(Action::ZoomIn);
    press_with(&mut h, Modifiers::COMMAND, Key::Minus);
    assert_eq!(h.state().view().zoom, 1.0);
}

#[test]
fn zoom_preset_sets_canvas_scale() {
    let mut h = harness();
    h.get_by_label("比例").click();
    h.run();
    h.get_by_label("150%").click();
    h.run();
    assert_eq!(h.state().view().zoom, 1.5);
}

#[test]
fn reset_shortcut_restores_exact_scale() {
    let mut h = harness();
    h.state_mut().perform(Action::ZoomOut);
    press_with(&mut h, Modifiers::COMMAND, Key::Num0);
    assert_eq!(h.state().view().zoom, 1.0);
}

#[test]
fn hiding_sheet_tabs_keeps_status_and_active_sheet() {
    let mut h = harness();
    h.state_mut().perform(Action::AddSheet);
    h.run();
    let r = root_id(&h);
    h.state_mut().perform(Action::ToggleSheetBar);
    h.run();
    assert!(h.query_by_label("＋").is_none());
    assert!(h.query_by_label("比例").is_some());
    assert_eq!(root_id(&h), r);
    h.state_mut()
        .run_for_agent("view.sheetBar", &Default::default())
        .unwrap();
    h.run();
    assert!(h.query_by_label("＋").is_some());
}

#[test]
fn status_visibility_is_independent_of_sheet_tabs() {
    let mut h = harness();
    h.state_mut().perform(Action::ToggleStatusBar);
    h.run();
    assert!(h.query_by_label("比例").is_none());
    assert!(h.query_by_label("＋").is_some());
    h.state_mut().perform(Action::ToggleSheetBar);
    h.state_mut()
        .run_for_agent("view.statusBar", &Default::default())
        .unwrap();
    h.run();
    assert!(h.query_by_label("比例").is_some());
    assert!(h.query_by_label("＋").is_none());
}

#[test]
fn navigation_tree_locates_nested_topics() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::ToggleOutline);
    h.run();
    h.get_by_label("画布 1 · 中心主题");
    h.get_by_label("A1").click();
    h.run();
    assert_eq!(h.state().selected(), Some(id_by_title(&h, "A1").as_str()));
}

#[test]
fn note_navigation_switches_sheets() {
    let mut h = harness();
    h.state_mut().perform(Action::ToggleNotes);
    h.run();
    h.get_by_label("没有笔记");
    let r = root_id(&h);
    let args = serde_json::json!({"topic":r,"text":"周报"});
    h.state_mut()
        .run_for_agent("insert.note", args.as_object().unwrap())
        .unwrap();
    h.state_mut().perform(Action::AddSheet);
    h.run();
    h.get_by_label("1 · 中心主题\n周报").click();
    h.run();
    assert_eq!(h.state().selected(), Some(r.as_str()));
    assert_eq!(root_id(&h), r);
}

#[test]
fn marker_tab_lists_labels_and_navigates() {
    let mut h = harness();
    h.state_mut().perform(Action::ToggleTags);
    h.run();
    for name in ["没有标签或标记", "主题树", "笔记列表", "标签与标记"] {
        h.get_by_label(name);
    }
    let r = root_id(&h);
    let args = serde_json::json!({"topic":r,"label":"周一"});
    h.state_mut()
        .run_for_agent("insert.label", args.as_object().unwrap())
        .unwrap();
    h.run();
    h.get_by_label("标签 · 周一　1 · 中心主题").click();
    h.run();
    assert_eq!(h.state().selected(), Some(r.as_str()));
}

#[test]
fn style_panel_from_agent_shows_topic_controls() {
    let mut h = harness();
    h.state_mut().perform(Action::TogglePanel);
    let r = root_id(&h);
    h.state_mut().select(Some(&r));
    h.state_mut()
        .run_for_agent("view.formatPanel.style", &Default::default())
        .unwrap();
    h.run();
    h.get_by_label("形状");
    h.get_by_label("填充颜色");
}

#[test]
fn map_panel_keeps_selection_and_edits_sheet() {
    let mut h = harness();
    build_small_tree(&mut h);
    let selected = id_by_title(&h, "A");
    h.state_mut().select(Some(&selected));
    h.state_mut().perform(Action::MapPanel);
    h.run();
    h.get_by_label("背景颜色 #FFF3BF").click();
    h.run();
    assert_eq!(h.state().selected(), Some(selected.as_str()));
    assert!(
        serde_json::to_string(&doc(&h).sheets()[0].extra)
            .unwrap()
            .contains("#FFF3BF")
    );
    h.get_by_label("▶").click();
    h.run();
    assert!(!h.state().panel_open());
}

#[test]
fn outline_uses_tree_order_and_edits_title() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::Outliner);
    h.run();
    h.get_by_label("A").click();
    h.run();
    press(&mut h, Key::ArrowDown);
    assert_eq!(h.state().selected(), Some(id_by_title(&h, "A1").as_str()));
    type_text(&mut h, "改名");
    press(&mut h, Key::Enter);
    id_by_title(&h, "改名");
    h.get_by_label("返回画布").click();
    h.run();
    assert!(!h.state().session().view().outliner);
}

#[test]
fn mind_map_returns_to_outline_selection() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::Outliner);
    h.run();
    h.get_by_label("A1").click();
    h.run();
    h.state_mut()
        .run_for_agent("view.mindMap", &Default::default())
        .unwrap();
    h.run();
    assert!(h.query_by_label("返回画布").is_none());
    assert_eq!(h.state().selected(), Some(id_by_title(&h, "A1").as_str()));
}

#[test]
fn switch_views_shortcut_is_bidirectional() {
    let mut h = harness();
    let mods = Modifiers::COMMAND | Modifiers::SHIFT;
    press_with(&mut h, mods, Key::M);
    h.get_by_label("返回画布");
    press_with(&mut h, mods, Key::M);
    assert!(h.query_by_label("返回画布").is_none());
}

#[test]
fn enter_creates_outline_row_and_starts_editing() {
    let mut h = harness();
    h.state_mut().perform(Action::Outliner);
    h.run();
    h.get_by_label("中心主题").click();
    h.run();
    press(&mut h, Key::Enter);
    assert!(h.state().is_editing());
    type_text(&mut h, "新行");
    press(&mut h, Key::Enter);
    assert_eq!(h.state().selected(), Some(id_by_title(&h, "新行").as_str()));
}

#[test]
fn outline_backspace_selects_adjacent_topic() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::Outliner);
    h.run();
    h.get_by_label("A").click();
    h.run();
    press(&mut h, Key::Backspace);
    assert_eq!(h.state().selected(), Some(id_by_title(&h, "B").as_str()));
    assert!(h.query_by_label("A1").is_none());
}

#[test]
fn outline_peer_button_jumps_over_children() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::Outliner);
    h.run();
    h.get_by_label("A").click();
    h.run();
    h.get_by_label("下一个同级").click();
    h.run();
    assert_eq!(h.state().selected(), Some(id_by_title(&h, "B").as_str()));
}

#[test]
fn outline_end_appends_to_title() {
    let mut h = harness();
    h.state_mut().perform(Action::Outliner);
    h.run();
    h.get_by_label("中心主题").click();
    h.run();
    h.get_by_label("标题末尾").click();
    h.run();
    type_text(&mut h, "追加");
    press(&mut h, Key::Enter);
    id_by_title(&h, "中心主题追加");
}

#[test]
fn command_left_inserts_at_title_start() {
    let mut h = harness();
    let r = root_id(&h);
    h.state_mut().select(Some(&r));
    press(&mut h, Key::F2);
    press_with(&mut h, Modifiers::COMMAND, Key::ArrowLeft);
    type_text(&mut h, "首");
    press(&mut h, Key::Enter);
    id_by_title(&h, "首中心主题");
}

#[test]
fn command_right_uses_live_draft() {
    let mut h = harness();
    let r = root_id(&h);
    h.state_mut().select(Some(&r));
    press(&mut h, Key::F2);
    press_with(&mut h, Modifiers::COMMAND, Key::ArrowLeft);
    type_text(&mut h, "首");
    press_with(&mut h, Modifiers::COMMAND, Key::ArrowRight);
    type_text(&mut h, "尾");
    press(&mut h, Key::Enter);
    id_by_title(&h, "首中心主题尾");
}

#[test]
fn command_enter_edits_draft_without_adding_parent() {
    let mut h = harness();
    build_small_tree(&mut h);
    let a = id_by_title(&h, "A");
    h.state_mut().select(Some(&a));
    let rev = doc(&h).revision();
    for key in [Key::Escape, Key::Enter] {
        press(&mut h, Key::F2);
        press_with(&mut h, Modifiers::COMMAND, Key::ArrowLeft);
        press_with(&mut h, Modifiers::COMMAND, Key::Enter);
        assert!(h.state().is_editing());
        assert_eq!(doc(&h).revision(), rev);
        press(&mut h, key);
    }
    id_by_title(&h, "\nA");
}

#[test]
fn select_all_and_escape_update_status() {
    let mut h = harness();
    build_small_tree(&mut h);
    press_with(&mut h, Modifiers::COMMAND, Key::A);
    assert_eq!(h.state().selection_count(), 4);
    h.get_by_label("已选 4 个主题");
    press(&mut h, Key::Escape);
    assert_eq!(h.state().selection_count(), 0);
}

#[test]
fn window_select_descendants() {
    let mut h = harness();
    build_small_tree(&mut h);
    let id = id_by_title(&h, "中心主题");
    h.state_mut().select(Some(&id));
    h.state_mut().perform(Action::SelectDescendants);
    assert_eq!(h.state().selection_count(), 3);
}

#[test]
fn window_select_siblings() {
    let mut h = harness();
    build_small_tree(&mut h);
    let id = id_by_title(&h, "A");
    h.state_mut().select(Some(&id));
    h.state_mut().perform(Action::SelectSiblings);
    assert_eq!(h.state().selection_count(), 2);
}

#[test]
fn window_select_same_level() {
    let mut h = harness();
    build_small_tree(&mut h);
    let id = id_by_title(&h, "A");
    h.state_mut().select(Some(&id));
    h.state_mut().perform(Action::SelectLevel);
    assert_eq!(h.state().selection_count(), 2);
}

#[test]
fn select_floating_picks_detached_topic() {
    let mut h = harness();
    h.state_mut().perform(Action::OpenPath(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/synthetic/unknown-fields.xmind"),
    ));
    h.run();

    let tid = id_by_title(&h, "自由主题");

    h.state_mut().perform(Action::SelectFloating);
    h.run();

    assert_eq!(h.state().selected(), Some(tid.as_str()));
    h.get_by_label("已选附属主题 1");
}

#[test]
fn select_floating_follows_current_sheet() {
    let mut h = harness();
    h.state_mut().perform(Action::OpenPath(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/synthetic/unknown-fields.xmind"),
    ));
    h.run();

    // 切换到第二张画布（无自由主题）
    h.state_mut().perform(Action::SwitchSheet(1));
    h.run();

    h.state_mut().perform(Action::SelectFloating);
    h.run();

    // 第二张画布无自由主题，选区应为空
    assert_eq!(h.state().selected(), None);
}

#[test]
fn select_callouts_picks_callout_topic() {
    let mut h = harness();
    h.state_mut().perform(Action::OpenPath(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/xmindparser-zen-attachment-callout.xmind"),
    ));
    h.run();

    let tid = id_by_title(&h, "Callout");

    h.state_mut().perform(Action::SelectCallouts);
    h.run();

    assert_eq!(h.state().selected(), Some(tid.as_str()));
    h.get_by_label("已选附属主题 1");
}

#[test]
fn select_callouts_follows_current_sheet() {
    let mut h = harness();
    h.state_mut().perform(Action::OpenPath(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/xmindparser-zen-attachment-callout.xmind"),
    ));
    h.run();

    // 切换到第二张画布（无标注）
    h.state_mut().perform(Action::SwitchSheet(1));
    h.run();

    h.state_mut().perform(Action::SelectCallouts);
    h.run();

    // 第二张画布无标注，选区应为空
    assert_eq!(h.state().selected(), None);
}

#[test]
fn select_summaries_picks_summary_topic() {
    let mut h = harness();
    h.state_mut().perform(Action::OpenPath(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/xmindparser-2026-clockwise-summary.xmind"),
    ));
    h.run();

    let tid = id_by_title(&h, "aaa");

    h.state_mut().perform(Action::SelectSummaries);
    h.run();

    assert_eq!(h.state().selected(), Some(tid.as_str()));
    h.get_by_label("已选附属主题 1");
}

#[test]
fn select_summaries_empty_after_add_sheet() {
    let mut h = harness();
    h.state_mut().perform(Action::OpenPath(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/xmindparser-2026-clockwise-summary.xmind"),
    ));
    h.run();

    // 新增空画布并自动切换
    h.state_mut().perform(Action::AddSheet);
    h.run();

    h.state_mut().perform(Action::SelectSummaries);
    h.run();

    // 新画布无概要主题，选区应为空
    assert_eq!(h.state().selected(), None);
}

#[test]
fn shift_arrow_up_selects() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::Outliner);
    h.run();
    h.get_by_label("B").click();
    h.run();
    assert_eq!(h.state().selection_count(), 1);
    press_with(&mut h, Modifiers::SHIFT, Key::ArrowUp);
    assert_eq!(h.state().selection_count(), 2);
    press_with(&mut h, Modifiers::SHIFT, Key::ArrowUp);
    assert_eq!(h.state().selection_count(), 3);
    press(&mut h, Key::Escape);
    assert_eq!(h.state().selection_count(), 0);
}

#[test]
fn shift_arrow_down_up_selects() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::Outliner);
    h.run();
    h.get_by_label("A").click();
    h.run();
    assert_eq!(h.state().selection_count(), 1);
    press_with(&mut h, Modifiers::SHIFT, Key::ArrowDown);
    assert_eq!(h.state().selection_count(), 2);
    press_with(&mut h, Modifiers::SHIFT, Key::ArrowDown);
    assert_eq!(h.state().selection_count(), 3);
    press_with(&mut h, Modifiers::SHIFT, Key::ArrowUp);
    assert_eq!(h.state().selection_count(), 2);
    press_with(&mut h, Modifiers::SHIFT, Key::ArrowUp);
    assert_eq!(h.state().selection_count(), 1);
    assert_eq!(h.state().selected(), Some(id_by_title(&h, "A").as_str()));
}

#[test]
fn test_full_screen_desktop() {
    let mut h = harness();
    assert_eq!(Action::ToggleFullScreen.command(), Some("view.fullScreen"));

    // 切换进入全屏
    h.state_mut().perform(Action::ToggleFullScreen);
    h.step();
    let cmds = &h.output().viewport_output[&egui::ViewportId::ROOT].commands;
    assert!(
        cmds.iter()
            .any(|c| matches!(c, egui::ViewportCommand::Fullscreen(true)))
    );

    // 下一帧不重发
    h.step();
    let cmds2 = &h.output().viewport_output[&egui::ViewportId::ROOT].commands;
    assert!(
        !cmds2
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Fullscreen(_)))
    );

    // 模拟系统反馈全屏已生效
    h.input_mut()
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .fullscreen = Some(true);
    h.step();

    // 再次切换应退出全屏
    let result = h
        .state_mut()
        .run_for_agent("view.fullScreen", &Default::default())
        .unwrap();
    assert_eq!(result["enabled"], false);

    h.step();
    assert!(
        h.output().viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Fullscreen(false)))
    );
    // 模拟从系统菜单再次全屏和退出
    h.step();
    assert!(h.state().session().view().full_screen);

    h.input_mut()
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .fullscreen = Some(false);
    h.step();

    // 外部退出后再次进入
    let result2 = h
        .state_mut()
        .run_for_agent("view.fullScreen", &Default::default())
        .unwrap();
    assert_eq!(result2["enabled"], true);
}

#[test]
fn full_screen_shortcut_preserves_selection() {
    let mut h = harness();
    let selected = h.state().selected().map(str::to_owned);
    let (mods, key) = if cfg!(target_os = "macos") {
        (
            Modifiers::CTRL | Modifiers::MAC_CMD | Modifiers::COMMAND,
            Key::F,
        )
    } else {
        (Modifiers::NONE, Key::F11)
    };
    press_with(&mut h, mods, key);
    assert!(h.state().session().view().full_screen);
    assert_eq!(h.state().selected(), selected.as_deref());
    press_with(&mut h, mods, key);
    assert!(!h.state().session().view().full_screen);
}

#[test]
fn minimize_desktop_round_trip() {
    let mut h = harness();
    assert_eq!(Action::Minimize.command(), Some("window.minimize"));

    // 触发最小化动作
    h.state_mut().perform(Action::Minimize);
    h.step();

    // 验证发出一次 Minimized(true) 命令
    let root = egui::ViewportId::ROOT;
    let cmds = &h.output().viewport_output[&root].commands;
    let count = cmds
        .iter()
        .filter(|c| matches!(c, egui::ViewportCommand::Minimized(true)))
        .count();
    assert_eq!(count, 1);

    assert!(h.state().session().view().minimized);
    // 下一帧无重发
    h.step();
    let cmds2 = &h.output().viewport_output[&root].commands;
    let count2 = cmds2
        .iter()
        .filter(|c| matches!(c, egui::ViewportCommand::Minimized(true)))
        .count();
    assert_eq!(count2, 0);

    // 模拟窗口恢复
    h.input_mut().viewports.get_mut(&root).unwrap().minimized = Some(false);
    h.step();

    // 验证会话状态已同步
    assert!(!h.state().session().view().minimized);

    // 再次通过 agent 请求最小化
    h.state_mut()
        .run_for_agent("window.minimize", &Default::default())
        .unwrap();
    h.step();

    // 检查请求已发出
    let cmds3 = &h.output().viewport_output[&root].commands;
    let count3 = cmds3
        .iter()
        .filter(|c| matches!(c, egui::ViewportCommand::Minimized(true)))
        .count();
    assert_eq!(count3, 1);
}

#[test]
fn quit_desktop() {
    let mut h = harness();
    build_small_tree(&mut h);
    let before = titles(&h);

    let v = h
        .state_mut()
        .run_for_agent("app.quit", &Default::default())
        .unwrap();
    assert_eq!(v["needsConfirmation"], true);
    assert_eq!(v["quitRequested"], false);
    assert!(
        h.state_mut()
            .run_for_agent("file.new", &Default::default())
            .is_err()
    );

    h.run();
    h.get_by_label("取消").click();
    h.run();
    assert!(!h.state().should_quit());
    assert_eq!(titles(&h), before);

    h.state_mut().perform(Action::Quit);
    h.run();
    h.get_by_label("保存").click();
    h.run();
    assert!(!h.state().should_quit());
    assert!(h.state().session().is_dirty());
    assert_eq!(titles(&h), before);
}

#[test]
fn quit_clean_desktop() {
    let mut h = harness();
    let v = h
        .state_mut()
        .run_for_agent("app.quit", &Default::default())
        .unwrap();
    assert_eq!(v["needsConfirmation"], false);
    assert_eq!(v["quitRequested"], true);
    h.run();
    assert!(h.state().should_quit());
    let r = h.state_mut().run_for_agent("file.new", &Default::default());
    assert!(r.is_err());
    assert_eq!(Action::Quit.command(), Some("app.quit"));
}

#[test]
fn new_tab_and_activate_and_quit_guard() {
    let mut h = harness();
    build_small_tree(&mut h);
    let before = titles(&h);

    // 新建标签页
    h.state_mut().perform(Action::NewTab);
    h.run();

    assert!(!h.state().session().is_dirty());
    assert_ne!(titles(&h), before);
    h.state_mut()
        .run_for_agent(
            "file.newTab",
            &serde_json::from_value(serde_json::json!({"activateIndex": 0})).unwrap(),
        )
        .unwrap();

    // 检查恢复：标题应与之前一致
    let after = titles(&h);
    assert_eq!(before, after);

    // 后台脏页保护：退出时若有未保存标签应弹出确认
    h.state_mut().perform(Action::ActivateTab(1));
    h.state_mut().perform(Action::Quit);
    assert_eq!(titles(&h), before);
    h.run();
    h.get_by_label("取消").click();
    h.run();
    assert!(!h.state().should_quit());
}

#[test]
fn cancelling_second_quit_prompt_preserves_both_tabs() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::NewTab);
    h.run();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::Quit);
    h.run();
    assert_eq!(h.state().session().tab_index(), 0);
    h.get_by_label("不保存").click();
    h.run();
    assert_eq!(h.state().session().tab_index(), 1);
    h.get_by_label("取消").click();
    h.run();
    assert!(!h.state().should_quit());
    assert_eq!(
        h.state().session().tabs().filter(|s| s.is_dirty()).count(),
        2
    );
}

#[test]
fn test_close_window_multi_tab() {
    let mut h = harness();
    build_small_tree(&mut h);
    let before = titles(&h);
    assert!(before.len() >= 2, "至少需要两个主题");

    // 多标签关闭：关闭当前干净标签，其他标签保留
    h.state_mut().perform(Action::NewTab);
    h.run();
    let count_before = h.state().session().tabs().count();
    h.state_mut()
        .run_for_agent("file.closeWindow", &Default::default())
        .unwrap();
    h.run();
    assert!(
        h.state().session().tabs().count() + 1 == count_before,
        "关闭后标签数应减少"
    );
    assert_eq!(titles(&h), before);
    assert!(!h.state().should_quit(), "多标签时不应退出");
    assert!(!h.state().should_close_window(), "多标签时不应关闭窗口");
}

#[test]
fn test_close_window_last_tab_vs_quit() {
    let mut h = harness();
    // 末页关闭请求关闭窗口，与退出不同
    h.state_mut()
        .run_for_agent("file.closeWindow", &Default::default())
        .unwrap();
    h.run();
    assert!(h.state().should_close_window(), "末页关闭应请求关闭窗口");
    assert!(
        !h.state().should_quit(),
        "末页关闭与退出不同，不应触发 quit"
    );
}

#[test]
fn test_close_window_dirty_confirm_cancel() {
    let mut h = harness();
    build_small_tree(&mut h);
    // 制造脏页
    h.state_mut().perform(Action::NewTab);
    h.run();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::CloseWindow);
    h.run();
    // 脏页弹框确认
    h.run();
    assert!(
        h.state_mut()
            .run_for_agent("file.newTab", &Default::default())
            .is_err()
    );
    h.get_by_label("取消").click();
    h.run();
    h.state_mut().perform(Action::CloseWindow);
    h.run();
    h.get_by_label("保存").click();
    h.run();
    // 取消后标签保留
    assert!(h.state().session().tabs().count() == 2, "取消后标签应保留");
    assert!(!h.state().should_close_window(), "取消后不应关闭窗口");
}

#[test]
fn test_close_window_dirty_discard() {
    let mut h = harness();
    build_small_tree(&mut h);
    // 制造脏页
    h.state_mut().perform(Action::NewTab);
    h.run();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::CloseWindow);
    h.run();
    // 脏页弹框选择不保存
    h.run();
    h.get_by_label("不保存").click();
    h.run();
    // 不保存后标签关闭
    assert!(
        h.state().session().tabs().count() == 1 && !h.state().should_close_window(),
        "不保存后应关闭标签或请求关闭窗口"
    );
}

#[test]
fn next_tab_rejected_while_editing() {
    let mut h = harness();
    h.state_mut().perform(Action::NewTab);
    h.run();
    let id = root_id(&h);
    h.state_mut().select(Some(&id));
    h.state_mut().perform(Action::StartEdit);
    h.run();
    type_text(&mut h, "保留草稿");
    assert!(h.state().is_editing());
    press_with(&mut h, Modifiers::CTRL, Key::Tab);
    h.state_mut().perform(Action::NextTab);
    assert_eq!(h.state().session().tab_index(), 1);
    assert!(h.state().is_editing());
    assert!(
        h.state_mut()
            .run_for_agent("window.nextTab", &Default::default())
            .is_err()
    );
    let result = h.state_mut().run_for_agent("file.new", &Default::default());
    assert!(result.is_err());
    assert!(h.state().is_editing());
}

#[test]
fn next_tab_rejected_while_confirm_dialog() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::New);
    h.run();
    let result = h
        .state_mut()
        .run_for_agent("sheet.add", &Default::default());
    assert!(result.is_err());
    h.get_by_label("取消").click();
    h.run();
    assert_eq!(h.state().session().doc().sheets().len(), 1);
}

#[test]
fn next_tab_shortcut_and_agent() {
    let mut h = harness();
    build_small_tree(&mut h);
    let before = titles(&h);
    let selection = h.state().selected().map(str::to_owned);
    h.state_mut().perform(Action::NewTab);
    h.run();
    press_with(&mut h, Modifiers::CTRL, Key::Tab);
    assert_eq!(h.state().session().tab_index(), 0);
    assert_eq!(titles(&h), before);
    assert_eq!(h.state().selected().map(str::to_owned), selection);
    h.state_mut()
        .run_for_agent("window.nextTab", &Default::default())
        .unwrap();
    assert_eq!(h.state().session().tab_index(), 1);
    h.state_mut().perform(Action::Quit);
    h.run();
    assert_eq!(h.state().session().tab_index(), 0);
    assert!(
        h.state_mut()
            .run_for_agent("window.nextTab", &Default::default())
            .is_err()
    );
    h.get_by_label("取消").click();
    h.run();
    assert!(!h.state().should_quit());
}

#[test]
fn next_tab_respects_sheet_rename() {
    let mut h = harness();
    h.state_mut().perform(Action::NewTab);
    h.state_mut().perform(Action::RenameSheet(0));
    h.state_mut().perform(Action::NextTab);
    assert!(
        h.state_mut()
            .run_for_agent("window.nextTab", &Default::default())
            .is_err()
    );
    assert_eq!(h.state().session().tab_index(), 1);
}

#[test]
fn desktop_prev_tab_navigate_and_discard() {
    let mut h = harness();
    build_small_tree(&mut h);
    let saved_titles = titles(&h);

    // 新建两个标签页（共 3 页，索引 0/1/2）
    h.state_mut().perform(Action::NewTab);
    h.state_mut().perform(Action::NewTab);
    h.run();

    // Ctrl+Shift+Tab 切到上一页（索引 1）
    press_with(&mut h, Modifiers::CTRL | Modifiers::SHIFT, Key::Tab);
    assert_eq!(h.state().session().tab_index(), 1);

    // Agent 命令 window.prevTab 回到索引 0，标题恢复
    let result = h
        .state_mut()
        .run_for_agent("window.prevTab", &Default::default())
        .unwrap();
    assert_eq!(h.state().session().tab_index(), 0);
    assert_eq!(titles(&h), saved_titles);

    assert_eq!(result["active"], 0);
    // Action::PrevTab 循环到末页（索引 2）
    h.state_mut().perform(Action::PrevTab);
    h.run();
    assert_eq!(h.state().session().tab_index(), 2);

    // Action::Quit 弹确认框（后台脏页 0）
    h.state_mut().perform(Action::Quit);
    h.run();

    assert_eq!(h.state().session().tab_index(), 0);
    // 退出确认时禁止切页及显式丢弃修改
    assert!(
        h.state_mut()
            .run_for_agent("window.prevTab", &Default::default())
            .is_err()
    );
    let discard_params: mm_session::Args =
        serde_json::from_value(serde_json::json!({"discardChanges": true})).unwrap();
    assert!(
        h.state_mut()
            .run_for_agent("file.new", &discard_params)
            .is_err()
    );

    // 点取消关闭确认框
    h.get_by_label("取消").click();
    h.run();

    // 3 页仍存在，标题保留
    assert_eq!(h.state().session().tabs().count(), 3);
    assert_eq!(titles(&h), saved_titles);
}

#[test]
fn desktop_prev_tab_blocked_during_edit() {
    let mut h = harness();
    build_small_tree(&mut h);

    // 新建第二页
    h.state_mut().perform(Action::NewTab);
    h.run();

    // 选中根节点并进入编辑
    let id = root_id(&h);
    h.state_mut().select(Some(&id));
    h.state_mut().perform(Action::StartEdit);
    h.run();
    type_text(&mut h, "未完成");

    // 反向快捷键被拒绝
    press_with(&mut h, Modifiers::CTRL | Modifiers::SHIFT, Key::Tab);
    // Action::PrevTab 被拒绝
    h.state_mut().perform(Action::PrevTab);
    h.run();
    // Agent 命令被拒绝
    assert!(
        h.state_mut()
            .run_for_agent("window.prevTab", &Default::default())
            .is_err()
    );

    // 索引仍为 1 且处于编辑态
    assert_eq!(h.state().session().tab_index(), 1);
    assert!(h.state().is_editing());
}

#[test]
fn prev_tab_search() {
    let mut h = harness();
    h.state_mut().perform(Action::NewTab);
    h.run();
    press_with(&mut h, Modifiers::COMMAND, Key::F);
    type_text(&mut h, "搜");
    assert!(h.state().is_typing());

    // 查找框输入期间，Agent 不能切走当前页
    for id in ["window.nextTab", "window.prevTab"] {
        assert!(
            h.state_mut()
                .run_for_agent(id, &Default::default())
                .is_err()
        );
    }

    // 标签索引不变
    assert_eq!(h.state().session().tab_index(), 1);
}

#[test]
fn test_prev_tab_cycles_backwards() {
    let mut h = harness();

    // 新建两个标签页，使总页数为三
    h.state_mut().perform(Action::NewTab);
    h.state_mut().perform(Action::NewTab);
    h.run();

    // 当前 tab_index == 2（最后一页）
    assert_eq!(h.state().session().tab_index(), 2);

    // 反复反向切页，预期循环序列 [1, 0, 2]
    let expected = [1, 0, 2];
    for &exp in &expected {
        press_with(&mut h, Modifiers::CTRL | Modifiers::SHIFT, Key::Tab);
        assert_eq!(h.state().session().tab_index(), exp);
    }
}

#[test]
fn desktop_tab_bar_toggle() {
    let mut h = harness();
    // 新建标签后标签栏可见
    h.state_mut().perform(Action::NewTab);
    h.run();
    h.get_by_label("2 · 未命名");
    // 隐藏标签栏
    press_with(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::T);
    assert!(h.query_by_label("2 · 未命名").is_none());
    assert_eq!(h.state().session().tab_index(), 1);
    // 切页后依然隐藏
    h.state_mut().perform(Action::PrevTab);
    h.run();
    assert!(h.query_by_label("2 · 未命名").is_none());
    assert_eq!(h.state().session().tab_index(), 0);
    // 恢复标签栏
    h.state_mut().perform(Action::ToggleTabBar);
    h.run();
    h.get_by_label("2 · 未命名");
}

#[test]
fn test_beginner_bar_toggle() {
    let mut h = harness();

    h.state_mut().perform(Action::ToggleBeginner);
    h.run();
    assert!(h.state().session().view().beginner_mode);

    h.get_by_label("单击选中主题，双击修改标题");
    h.state_mut().perform(Action::GoToCentral);
    h.run();
    h.get_by_label("按空格改标题，按 Tab 添加子主题。用「视图」中的「适应窗口」查看全图。");
    h.state_mut().perform(Action::StartEdit);
    h.run();
    h.get_by_label("Enter 确认，Esc 取消编辑");
    press(&mut h, Key::Escape);
    h.get_by_label("关闭提示").click();
    h.run();

    assert!(h.query_by_label("关闭提示").is_none());
    assert!(!h.state().session().view().beginner_mode);
}

#[test]
fn beginner_tips_for_read_only_document() {
    let mut h = harness();
    h.state_mut().perform(Action::OpenPath(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/synthetic/legacy-xml-only.xmind"),
    ));
    h.state_mut()
        .run_for_agent("view.beginnerMode", &Default::default())
        .unwrap();
    h.run();
    h.get_by_label("只读模式，可通过主题导航浏览内容");
    assert!(h.query_by_label("单击选中主题，双击修改标题").is_none());
    assert!(!h.state().session().is_dirty());
}

#[test]
fn toolbar_zoom_in_both_modes() {
    let mut h = harness();
    h.state_mut().perform(Action::ToolbarStyle(true));
    h.run();

    let zoom_before = h.state().view().zoom;
    h.get_by_label("工具栏·放大").click();
    h.run();
    assert!(h.state().view().zoom > zoom_before);

    h.state_mut().perform(Action::ToolbarStyle(false));
    h.run();
    let w_icons = h.get_by_label("工具栏·放大").rect().width();
    let zoom = h.state().view().zoom;
    h.get_by_label("工具栏·缩小").click();
    h.run();
    assert!(h.state().view().zoom < zoom);

    h.state_mut().perform(Action::ToolbarStyle(true));
    h.run();
    let w_text = h.get_by_label("工具栏·放大").rect().width();
    assert!(w_text > w_icons);
}

#[test]
fn toolbar_history_and_editing() {
    use egui_kittest::kittest::NodeT;

    let mut h = harness();
    h.run();
    assert!(h.get_by_label("工具栏·撤销").accesskit_node().is_disabled());

    h.get_by_label("工具栏·子主题").click();
    h.run();
    assert!(h.get_by_label("工具栏·撤销").accesskit_node().is_disabled());

    press(&mut h, Key::Enter);
    h.run();
    assert!(!h.get_by_label("工具栏·撤销").accesskit_node().is_disabled());

    h.get_by_label("工具栏·撤销").click();
    h.run();
    assert_eq!(titles(&h).len(), 1);
    h.get_by_label("工具栏·重做").click();
    h.run();
    assert_eq!(titles(&h).len(), 2);
}

#[test]
fn toolbar_read_only_and_agent_style() {
    use egui_kittest::kittest::NodeT;
    let mut h = harness();
    h.state_mut().perform(Action::OpenPath(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/synthetic/legacy-xml-only.xmind"),
    ));
    h.state_mut()
        .run_for_agent(
            "view.toolbarStyle",
            &[("style".to_owned(), "iconsAndText".into())]
                .into_iter()
                .collect(),
        )
        .unwrap();
    h.run();
    assert!(h.state().session().toolbar_text());
    assert!(
        h.get_by_label("工具栏·子主题")
            .accesskit_node()
            .is_disabled()
    );
    assert!(!h.get_by_label("工具栏·放大").accesskit_node().is_disabled());
    assert!(!h.state().session().is_dirty());
}

#[test]
fn marker_panel_add_replace_remove_and_undo_each_click() {
    let mut h = harness();
    build_small_tree(&mut h);
    let a = id_by_title(&h, "A");
    h.state_mut().select(Some(&a));
    h.state_mut().perform(Action::MarkerPanel);
    h.run();
    let key = doc(&h).find(&a).unwrap();

    for (label, expected) in [
        ("priority-1", Some("priority-1")),
        ("priority-2", Some("priority-2")),
        ("移除 · priority-2", None),
    ] {
        h.get_by_label(label).click();
        h.run();
        assert_eq!(
            doc(&h).topic(key).unwrap().extra.get("markers").cloned(),
            expected.map(|id| serde_json::json!([{"markerId": id}])),
        );
    }

    for expected in [Some("priority-2"), Some("priority-1"), None] {
        h.state_mut().perform(Action::Undo);
        h.run();
        assert_eq!(
            doc(&h).topic(key).unwrap().extra.get("markers").cloned(),
            expected.map(|id| serde_json::json!([{"markerId": id}])),
        );
    }

    h.get_by_label("▶").click();
    h.run();
    assert!(!h.state().panel_open());
}

#[test]
fn marker_panel_keeps_other_groups_on_a_real_topic() {
    let mut h = harness_with(App::new(
        attachment_sample(),
        Box::new(FakeDialogs::default()),
    ));
    let a = id_by_title(&h, "makers topic");
    let key = doc(&h).find(&a).unwrap();
    let before = doc(&h).topic(key).unwrap().extra["markers"].clone();
    h.state_mut().select(None);
    h.run();
    h.get_by_label("标记").click();
    h.run();
    h.get_by_label("请单选一个主题");
    assert!(h.query_by_label("priority-1").is_none());
    h.state_mut().select(Some(&a));
    h.run();
    h.get_by_label("移除 · priority-2");
    h.get_by_label("priority-1").click();
    h.run();
    assert_eq!(
        doc(&h).topic(key).unwrap().extra["markers"],
        serde_json::json!([
            {"markerId":"priority-1"}, {"markerId":"smiley-smile"},
            {"markerId":"task-oct"}, {"markerId":"flag-orange"}
        ])
    );
    h.state_mut().perform(Action::Undo);
    h.run();
    assert_eq!(doc(&h).topic(key).unwrap().extra["markers"], before);
    assert!(!h.state().session().is_dirty());
}

#[test]
fn palette_panel_colors_canvas_and_keeps_selection() {
    let mut h = harness();
    build_small_tree(&mut h);
    let a = id_by_title(&h, "A");
    h.state_mut().select(Some(&a));
    let before = doc(&h).sheets()[0].extra.clone();
    h.state_mut().perform(Action::ColorThemePanel);
    h.run();
    h.get_by_label("海湾").click();
    h.run();
    assert_eq!(h.state().selected(), Some(a.as_str()));
    assert_eq!(h.state().layout().unwrap().background.to_hex(), "#F0F5FA");
    assert_eq!(
        doc(&h).sheets()[0].extra["theme"]["centralTopic"]["properties"]["svg:fill"],
        "#1a2a3a"
    );
    h.state_mut().perform(Action::Undo);
    h.run();
    assert_eq!(doc(&h).sheets()[0].extra, before);
    h.get_by_label("▶").click();
    h.run();
    assert!(!h.state().panel_open());
}

#[test]
fn desktop_colored_branch() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::MapPanel);
    h.run();
    h.get_by_label("分支·松雾").click();
    h.run();
    let c1: Vec<String> = h
        .state()
        .layout()
        .unwrap()
        .nodes
        .iter()
        .filter(|n| n.depth == 1)
        .map(|n| n.style.line_color.to_hex())
        .collect();
    assert_eq!(c1.len(), 2);
    assert_ne!(c1[0], c1[1]);
    h.get_by_label("关闭彩虹分支").click();
    h.run();
    let c2: Vec<String> = h
        .state()
        .layout()
        .unwrap()
        .nodes
        .iter()
        .filter(|n| n.depth == 1)
        .map(|n| n.style.line_color.to_hex())
        .collect();
    assert_eq!(c2[0], c2[1]);
    h.state_mut().perform(Action::Undo);
    h.run();
    let c3: Vec<String> = h
        .state()
        .layout()
        .unwrap()
        .nodes
        .iter()
        .filter(|n| n.depth == 1)
        .map(|n| n.style.line_color.to_hex())
        .collect();
    assert_eq!(c3, c1);
}

#[test]
fn overview_toggle_and_rect() {
    let mut h = harness();
    h.state_mut().perform(Action::ToggleOverview);
    h.run();
    assert!(h.state().session().view().overview);
    assert!(h.state().overview_rect().is_some());
    h.state_mut().perform(Action::Outliner);
    h.run();
    assert!(h.state().overview_rect().is_none());
    h.state_mut().perform(Action::MindMap);
    h.run();
    assert!(h.state().overview_rect().is_some());
    h.state_mut().perform(Action::ToggleOverview);
    h.run();
    assert!(!h.state().session().view().overview);
    assert!(h.state().overview_rect().is_none());
}

#[test]
fn overview_click_right_pan_decreases() {
    let mut h = harness();
    h.state_mut().perform(Action::ToggleOverview);
    h.run();
    h.state_mut().perform(Action::GoToCentral);
    h.run();
    let selected = h.state().selected().unwrap().to_owned();
    let before = h.state().view().pan.x;
    let rect = h.state().overview_rect().unwrap();
    let pos = egui::pos2(rect.right() - 10.0, rect.center().y);
    click_at(&mut h, pos);
    h.run();
    assert!(h.state().view().pan.x < before);
    assert_eq!(h.state().selected(), Some(selected.as_str()));
    assert!(!h.state().session().is_dirty());
}

#[test]
fn overview_drag_direction() {
    let mut h = harness();
    h.state_mut().perform(Action::ToggleOverview);
    h.run();
    h.state_mut().perform(Action::ZoomIn);
    h.run();
    let zoom = h.state().view().zoom;
    let rect = h.state().overview_rect().unwrap();
    let start = rect.center();
    let pan_before = h.state().view().pan.x;
    h.hover_at(start);
    pointer(&mut h, start, true);
    h.run();
    h.hover_at(start + egui::vec2(50., 0.));
    h.run();
    pointer(&mut h, egui::pos2(start.x + 50.0, start.y), false);
    h.run();
    assert!(h.state().view().pan.x < pan_before);
    assert_eq!(h.state().view().zoom, zoom);
    assert!(!h.state().session().is_dirty());
}

#[test]
fn overview_add_and_switch_sheet() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::ToggleOverview);
    h.run();
    let count = h.state().layout().unwrap().nodes.len();
    assert!(count > 1);
    h.state_mut().perform(Action::AddSheet);
    h.run();
    assert!(h.state().overview_rect().is_some());
    assert_eq!(h.state().layout().unwrap().nodes.len(), 1);
    assert_eq!(h.state().sheet(), 1);
    h.state_mut().perform(Action::SwitchSheet(0));
    h.run();
    assert!(h.state().overview_rect().is_some());
    assert_eq!(h.state().layout().unwrap().nodes.len(), count);
    assert_eq!(h.state().sheet(), 0);
}

#[test]
fn desktop_navigate_folded() {
    let mut h = harness();
    build_small_tree(&mut h);
    let a = id_by_title(&h, "A");

    h.state_mut().select(Some(&a));
    h.run();

    // 折叠 A
    h.state_mut().perform(Action::ToggleFold);
    h.run();

    // 折叠后向右不能选中隐藏的 A1
    press(&mut h, Key::ArrowRight);
    let sel = h.state().selected();
    assert_eq!(sel, Some(a.as_str()));
}

#[test]
fn desktop_navigate_edit_focus() {
    let mut h = harness();
    build_small_tree(&mut h);
    let a = id_by_title(&h, "A");

    h.state_mut().select(Some(&a));
    h.run();

    // 进入编辑模式
    h.state_mut().perform(Action::StartEdit);
    h.run();

    // 编辑中方向键应交给输入框
    press(&mut h, Key::ArrowRight);
    assert!(h.state().is_editing());
    assert_eq!(h.state().selected(), Some(a.as_str()));
}

#[test]
fn desktop_navigate_no_selection() {
    let mut h = harness();
    build_small_tree(&mut h);
    let root = root_id(&h);

    // 无选区时导航应选中中心
    h.state_mut().select(None);
    h.run();

    press(&mut h, Key::ArrowRight);
    let sel = h.state().selected();
    assert_eq!(sel, Some(root.as_str()));
}

#[test]
fn navigate_agent_and_keyboard_share_current_sheet_and_selection() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::SelectAll);
    h.run();
    assert_eq!(h.state().selection_count(), 4);
    press(&mut h, Key::ArrowDown);
    assert_eq!(h.state().selected(), Some(root_id(&h).as_str()));
    let args = serde_json::json!({"direction":"right"});
    let result = h
        .state_mut()
        .run_for_agent("select.navigate", args.as_object().unwrap())
        .unwrap();
    assert_eq!(result["focus"], id_by_title(&h, "A"));
    assert_eq!(h.state().selected(), result["focus"].as_str());
    h.state_mut().perform(Action::AddSheet);
    h.run();
    h.state_mut().select(None);
    let result = h
        .state_mut()
        .run_for_agent("select.navigate", args.as_object().unwrap())
        .unwrap();
    assert_eq!(result["sheetIndex"], 1);
    assert_eq!(h.state().selected(), result["focus"].as_str());
}

#[test]
fn desktop_select_extend_shift_arrow() {
    let mut h = harness();
    build_small_tree(&mut h);
    let root = root_id(&h);
    h.state_mut().select(Some(&root));
    h.run();

    // Shift+Right 扩展选择到 2 个
    press_with(&mut h, Modifiers::SHIFT, Key::ArrowRight);
    assert_eq!(h.state().selection_count(), 2);

    // 再右到 3 个
    press_with(&mut h, Modifiers::SHIFT, Key::ArrowRight);
    assert_eq!(h.state().selection_count(), 3);

    // 左仍 3 个（extend 只增不减）
    press_with(&mut h, Modifiers::SHIFT, Key::ArrowLeft);
    assert_eq!(h.state().selection_count(), 3);

    // Escape 清空选择
    press(&mut h, Key::Escape);
    assert_eq!(h.state().selection_count(), 0);
}

#[test]
fn desktop_select_extend_editing_mode() {
    let mut h = harness();
    build_small_tree(&mut h);
    let root = root_id(&h);
    h.state_mut().select(Some(&root));
    h.run();

    // 进入编辑模式
    h.state_mut().perform(Action::StartEdit);
    h.run();
    assert!(h.state().is_editing());

    // 编辑模式下 Shift+Right 不改变单选
    let count_before = h.state().selection_count();
    press_with(&mut h, Modifiers::SHIFT, Key::ArrowRight);
    h.run();
    assert_eq!(h.state().selection_count(), count_before);
    assert!(h.state().is_editing());
}

#[test]
fn select_extend_agent_resumes_keyboard_focus_and_rejects_bad_ids() {
    let mut h = harness();
    build_small_tree(&mut h);
    let root = root_id(&h);
    let a = id_by_title(&h, "A");
    let a1 = id_by_title(&h, "A1");
    h.state_mut().select(Some(&root));
    press_with(&mut h, Modifiers::SHIFT, Key::ArrowRight);
    let step = serde_json::json!({"direction":"right"});
    let v = h
        .state_mut()
        .run_for_agent("select.extend", step.as_object().unwrap())
        .unwrap();
    assert_eq!(v["focus"], a1);
    assert_eq!(h.state().selection_count(), 3);
    let bad = serde_json::json!({"topic":["missing",a],"direction":"right"});
    assert!(
        h.state_mut()
            .run_for_agent("select.extend", bad.as_object().unwrap())
            .is_err()
    );
    assert_eq!(h.state().selection_count(), 3);
    press_with(&mut h, Modifiers::SHIFT, Key::ArrowLeft);
    let v = h
        .state_mut()
        .run_for_agent("select.extend", step.as_object().unwrap())
        .unwrap();
    assert_eq!(v["focus"], a1);
    assert_eq!(h.state().selection_count(), 3);
}

#[test]
fn select_extend_leaves_search_keys_to_the_input() {
    let mut h = harness();
    build_small_tree(&mut h);
    let root = root_id(&h);
    h.state_mut().select(Some(&root));
    press_with(&mut h, Modifiers::COMMAND, Key::F);
    type_text(&mut h, "搜");
    assert!(h.state().is_typing());
    let before = h.state().selected().map(str::to_owned);
    press_with(&mut h, Modifiers::SHIFT, Key::ArrowRight);
    press(&mut h, Key::ArrowRight);
    assert_eq!(h.state().selected(), before.as_deref());
    assert!(h.state().is_typing());
}

fn drag_canvas(h: &mut Harness<'_, App>, from: Pos2, to: Pos2, modifiers: Modifiers) {
    h.event(egui::Event::ModifiersChanged(modifiers));
    h.hover_at(from);
    h.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers,
    });
    h.run();
    let steps = 5;
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let pos = from + t * (to - from);
        h.hover_at(pos);
        h.run();
    }
    h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers,
    });
    h.run();
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.run();
}

#[test]
fn box_select_and_pan() {
    let mut h = harness();
    h.run();
    let id = root_id(&h);
    h.state_mut().select(None);
    let rect = h.state().topic_screen_rect(&id).unwrap();

    // 普通拖空白平移
    let blank = Pos2::new(rect.right() + 60.0, rect.bottom() + 60.0);
    let pan_before = h.state().view().pan;
    drag_canvas(
        &mut h,
        blank,
        blank + egui::vec2(65.0, 55.0),
        Modifiers::NONE,
    );
    let pan_after = h.state().view().pan;
    assert_ne!(pan_before, pan_after, "空白拖拽应平移视图");

    // 缩放
    h.state_mut().perform(Action::ZoomIn);
    h.run();

    // Shift 从根外逆向框根
    h.state_mut().select(None);
    let rect2 = h.state().topic_screen_rect(&id).unwrap();
    let outside = Pos2::new(rect2.right() + 50.0, rect2.bottom() + 50.0);
    let pan_stable = h.state().view().pan;
    drag_canvas(
        &mut h,
        outside,
        rect2.max - egui::vec2(2.0, 2.0),
        Modifiers::SHIFT,
    );
    assert_eq!(h.state().selected(), Some(id.as_str()));
    assert_eq!(h.state().view().pan, pan_stable, "框选不应平移");
}

#[test]
fn box_select_overview_shift_drag_pans_and_keeps_selection() {
    let mut h = harness();
    h.run();
    let id = root_id(&h);
    h.state_mut().select(Some(&id));
    h.state_mut().perform(Action::ToggleOverview);
    h.run();
    let center = h.state().overview_rect().unwrap().center();
    let pan_before = h.state().view().pan.x;
    drag_canvas(
        &mut h,
        center,
        center + egui::vec2(25.0, 0.0),
        egui::Modifiers::SHIFT,
    );
    assert!(h.state().view().pan.x < pan_before);
    assert_eq!(h.state().selected(), Some(id.as_str()));
}

#[test]
fn box_select_editing_survives_invalid_agent_and_shift_drag() {
    let mut h = harness();
    h.run();
    let id = root_id(&h);
    h.state_mut().select(Some(&id));
    h.state_mut().perform(Action::StartEdit);
    h.run();
    assert!(h.state().is_editing());
    let result = h.state_mut().run_for_agent(
        "select.boxSelect",
        serde_json::json!({"x1":999,"x2":1000,"y1":999,"y2":1000})
            .as_object()
            .unwrap(),
    );
    assert!(result.is_err());
    assert_eq!(h.state().selected(), Some(id.as_str()));
    assert!(h.state().is_editing());
    let base = h.state().topic_screen_rect(&id).unwrap().max + egui::vec2(35.0, 35.0);
    drag_canvas(
        &mut h,
        base,
        base + egui::vec2(30.0, 20.0),
        egui::Modifiers::SHIFT,
    );
    assert_eq!(h.state().selected(), Some(id.as_str()));
    assert!(h.state().is_editing());
}

#[test]
fn box_select_union_covers_all_nodes() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.run();
    let root = root_id(&h);
    let a = id_by_title(&h, "A");
    let a1 = id_by_title(&h, "A1");
    let b = id_by_title(&h, "B");
    let union = h
        .state()
        .topic_screen_rect(&root)
        .unwrap()
        .union(h.state().topic_screen_rect(&a).unwrap())
        .union(h.state().topic_screen_rect(&b).unwrap())
        .union(h.state().topic_screen_rect(&a1).unwrap())
        .expand(10.);
    drag_canvas(&mut h, union.min, union.max, Modifiers::SHIFT);
    assert_eq!(h.state().selection_count(), 4);
    let blank = egui::Rect::from_min_size(union.min - egui::vec2(35., 35.), egui::vec2(30., 30.));
    drag_canvas(&mut h, blank.min, blank.max, Modifiers::SHIFT);
    assert_eq!(h.state().selection_count(), 0);
    let nr = h.state().layout().unwrap().nodes[0].rect;
    let edge = egui::Rect::from_min_max(
        egui::pos2(nr.right(), nr.y),
        egui::pos2(nr.right() + 1., nr.bottom()),
    );
    let r = h
        .state_mut()
        .run_for_agent(
            "select.boxSelect",
            serde_json::json!({"x1":edge.min.x,"y1":edge.min.y,"x2":edge.max.x,"y2":edge.max.y})
                .as_object()
                .unwrap(),
        )
        .unwrap();
    assert_eq!(r["topics"], serde_json::json!([]));
    let inner = egui::Rect::from_min_max(
        egui::pos2(nr.right() - 0.5, nr.y),
        egui::pos2(nr.right() + 0.5, nr.bottom()),
    );
    let r2 = h.state_mut().run_for_agent(
        "select.boxSelect",
        serde_json::json!({"x1":inner.min.x,"y1":inner.min.y,"x2":inner.max.x,"y2":inner.max.y})
            .as_object().unwrap(),
    ).unwrap();
    assert_eq!(r2["topics"], serde_json::json!([root]));
    assert_eq!(h.state().selection_count(), 1);
}

#[test]
fn box_select_preserves_typing_and_selection() {
    let mut h = harness();
    h.run();
    let root = root_id(&h);
    h.state_mut().select(Some(&root));
    press_with(&mut h, Modifiers::COMMAND, Key::F);
    type_text(&mut h, "搜");
    let before = h.state().selected().map(str::to_owned);
    assert!(h.state().is_typing());
    let r = h.state().topic_screen_rect(&root).unwrap();
    let blank = egui::Rect::from_min_size(
        egui::pos2(r.max.x + 50., r.max.y + 50.),
        egui::vec2(30., 30.),
    );
    drag_canvas(&mut h, blank.min, blank.max, Modifiers::SHIFT);
    assert_eq!(h.state().selected(), before.as_deref());
    assert!(h.state().is_typing());
}

#[test]
fn add_button_desktop() {
    let mut h = harness();
    h.run();
    let rid = root_id(&h);

    h.state_mut().select(Some(&rid));
    h.run();

    let rect = h.state().topic_screen_rect(&rid).unwrap();

    drag_canvas(
        &mut h,
        rect.max + egui::vec2(50., 50.),
        rect.max + egui::vec2(120., 90.),
        Modifiers::NONE,
    );
    h.state_mut().perform(Action::ZoomIn);
    h.run();

    let rect = h.state().topic_screen_rect(&rid).unwrap();

    assert_ne!(h.state().view().pan, egui::Vec2::ZERO);
    let click_pos = egui::pos2(rect.right() + 12.0, rect.top() - 12.0);
    click_at(&mut h, click_pos);
    h.run();

    let after = titles(&h);
    assert_eq!(after, vec!["中心主题", "分支主题 1"]);

    assert!(h.state().is_editing());

    let new_id = id_by_title(&h, "分支主题 1");
    assert_eq!(h.state().selected(), Some(new_id.as_str()));

    press(&mut h, Key::Enter);
    h.run();

    h.state_mut().perform(Action::Undo);
    h.run();
    let titles_after_undo = titles(&h);
    assert_eq!(titles_after_undo, vec!["中心主题"]);
}
#[test]
fn add_button_misses_outside() {
    let mut h2 = harness();
    h2.run();
    let root_id2 = root_id(&h2);
    h2.state_mut().select(Some(&root_id2));
    h2.run();

    let rect2 = h2.state().topic_screen_rect(&root_id2).unwrap();
    let blank_pos = egui::pos2(rect2.right() + 35., rect2.top() - 12.);
    click_at(&mut h2, blank_pos);
    h2.run();

    let titles_blank = titles(&h2);
    assert_eq!(titles_blank, vec!["中心主题"], "空白点击不应追加子主题");
}

#[test]
fn add_button_does_not_capture_clicks_for_locked_parent() {
    let mut h = harness();
    h.state_mut().perform(Action::OpenPath(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/synthetic/unknown-fields.xmind"),
    ));
    h.run();
    let venue = id_by_title(&h, "场地");
    h.state_mut().select(Some(&venue));
    h.run();
    let rect = h.state().topic_screen_rect(&venue).unwrap();
    click_at(&mut h, rect.right_top() + egui::vec2(12., -12.));
    assert_eq!(h.state().selected(), None);
    assert!(!h.state().is_editing());
    assert!(!h.state().session().is_dirty());
    assert!(!h.state().session().can_undo());
}

#[test]
fn toggle_add_topic_button_hides_and_shows() {
    let mut h = harness();
    h.run();

    let rid = root_id(&h);
    h.state_mut().select(Some(&rid));

    // 隐藏添加主题按钮
    h.state_mut().perform(Action::ToggleAddTopicButton);
    h.run();

    assert_eq!(h.state().selected(), Some(rid.as_str()));
    let pos = h.state().topic_screen_rect(&rid).unwrap().right_top() + egui::vec2(12., -12.);
    click_at(&mut h, pos);
    h.run();
    assert!(h.state().selected().is_none());
    assert_eq!(titles(&h), ["中心主题"]);
    assert!(!h.state().is_editing());
    assert!(!h.state().session().is_dirty());

    h.state_mut().perform(Action::AddSheet);
    h.run();
    assert_eq!(h.state().sheet(), 1);
    let other = root_id(&h);
    h.state_mut().select(Some(&other));
    h.run();
    let pos = h.state().topic_screen_rect(&other).unwrap().right_top() + egui::vec2(12., -12.);
    click_at(&mut h, pos);
    h.run();
    assert!(h.state().selected().is_none());
    assert_eq!(titles(&h).len(), 1);
    h.state_mut().perform(Action::SwitchSheet(0));
    h.run();

    // 切到新标签页再切回
    h.state_mut().perform(Action::NewTab);
    h.run();
    assert!(!h.state().session().add_topic_button());
    h.state_mut().perform(Action::ActivateTab(0));
    h.run();

    assert!(!h.state().session().add_topic_button());
    h.state_mut().select(Some(&rid));
    h.state_mut().perform(Action::ToggleAddTopicButton);
    h.run();
    let rect = h.state().topic_screen_rect(&rid).unwrap();
    let pos = rect.right_top() + egui::vec2(12., -12.);
    click_at(&mut h, pos);
    h.run();

    // 显示后应新增"分支主题 1"并处于编辑状态
    assert_eq!(titles(&h), ["中心主题", "分支主题 1"]);
    assert!(h.state().is_editing());
}

#[test]
fn default_zoom_desktop() {
    // NewTab 应用默认缩放
    let mut h = harness();
    h.state_mut().perform(Action::NewTab);
    h.run();
    assert_eq!(h.state().view().zoom, 1.0);

    // 设置 150% 后新页生效
    h.state_mut()
        .run_for_agent(
            "pref.defaultZoom",
            &serde_json::from_value(serde_json::json!({"percent": 150})).unwrap(),
        )
        .unwrap();
    h.state_mut().perform(Action::NewTab);
    h.run();
    assert_eq!(h.state().view().zoom, 1.5);

    // 旧页不受影响
    h.state_mut().perform(Action::PrevTab);
    h.run();
    assert_eq!(h.state().view().zoom, 1.0);

    // ZoomIn 正常
    h.state_mut().perform(Action::ZoomIn);
    h.run();
    assert_eq!(h.state().view().zoom, 1.2);
    h.state_mut().perform(Action::NextTab);
    assert_eq!(h.state().view().zoom, 1.5);
    h.state_mut().perform(Action::PrevTab);
    assert_eq!(h.state().view().zoom, 1.2);
    h.state_mut().perform(Action::New);
    h.run();
    assert_eq!(h.state().view().zoom, 1.5);
    h.state_mut().perform(Action::ZoomReset);
    h.state_mut()
        .run_for_agent("file.new", &Default::default())
        .unwrap();
    assert_eq!(h.state().view().zoom, 1.5);

    // OpenPath 应用默认缩放
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/synthetic/unknown-fields.xmind");
    let mut h2 = harness();
    h2.state_mut()
        .run_for_agent(
            "pref.defaultZoom",
            &serde_json::from_value(serde_json::json!({"percent": 200})).unwrap(),
        )
        .unwrap();
    h2.state_mut().perform(Action::OpenPath(fixture));
    h2.run();
    assert_eq!(h2.state().view().zoom, 2.0);
}
#[test]
fn default_zoom_menu_affects_future_tabs_only() {
    let mut h = harness();
    for label in ["比例", "默认缩放", "默认 80%"] {
        h.get_by_label(label).click();
        h.run();
    }
    assert_eq!(h.state().view().zoom, 1.0);
    h.state_mut().perform(Action::NewTab);
    h.run();
    assert_eq!(h.state().view().zoom, 0.8);
}

#[test]
fn appearance_menu_switches_theme() {
    let mut h = harness();

    h.get_by_label("外观").click();
    h.run();

    h.get_by_label("深色").click();
    h.run();
    assert_eq!(h.state().session().appearance(), "dark");
    assert_eq!(h.ctx.theme(), egui::Theme::Dark);

    h.get_by_label("外观").click();
    h.run();
    h.get_by_label("浅色").click();
    h.run();
    assert_eq!(h.state().session().appearance(), "default");
    assert_eq!(h.ctx.theme(), egui::Theme::Light);

    h.get_by_label("外观").click();
    h.run();
    h.get_by_label("跟随系统").click();
    h.run();
    assert_eq!(h.state().session().appearance(), "auto");
    assert!(!h.state().session().is_dirty());
}

#[test]
fn appearance_system_theme_change() {
    let mut h = harness();

    h.input_mut().system_theme = Some(egui::Theme::Light);
    h.run();
    assert_eq!(h.ctx.theme(), egui::Theme::Light);
    h.input_mut().system_theme = Some(egui::Theme::Dark);
    h.run();
    assert_eq!(h.ctx.theme(), egui::Theme::Dark);
    assert!(!h.state().session().is_dirty());
}

#[test]
fn appearance_via_agent() {
    let mut h = harness();

    h.input_mut().system_theme = Some(egui::Theme::Light);
    h.state_mut()
        .run_for_agent(
            "pref.appearance",
            &serde_json::from_value(serde_json::json!({"mode": "dark"})).unwrap(),
        )
        .unwrap();
    h.run();

    assert_eq!(h.state().session().appearance(), "dark");
    assert_eq!(h.ctx.theme(), egui::Theme::Dark);
    h.input_mut().system_theme = Some(egui::Theme::Dark);
    h.run();
    h.input_mut().system_theme = Some(egui::Theme::Light);
    h.run();
    assert_eq!(h.ctx.theme(), egui::Theme::Dark);
    assert!(!h.state().session().is_dirty());
}

#[test]
fn floating_toolbar_marker_style_note_undo_cancel() {
    let mut h = harness();
    let rid = root_id(&h);
    let pos = center_of(&h, "中心主题");
    click_at(&mut h, pos);

    h.get_by_label("快捷图标").click();
    h.run();
    assert_eq!(h.state().session().view().format_panel, Some("marker"),);
    let sel = h.state().selected();
    assert_eq!(sel, Some(rid.as_str()));

    h.get_by_label("快捷样式").click();
    h.run();
    assert_eq!(h.state().session().view().format_panel, Some("style"),);

    h.get_by_label("快捷笔记").click();
    h.run();
    type_text(&mut h, "测试笔记内容");
    h.get_by_label("保存笔记").click();
    h.run();

    let d = doc(&h);
    let topic = d.topic(d.find(&rid).unwrap()).unwrap();
    let notes = topic.extra.get("notes").unwrap();
    let content = notes
        .pointer("/plain/content")
        .and_then(|v| v.as_str())
        .unwrap();
    assert!(content.contains("测试笔记内容"));

    h.state_mut().perform(Action::Undo);
    let doc_after = doc(&h);
    let topic_after = doc_after.topic(doc_after.find(&rid).unwrap()).unwrap();
    let notes_after = topic_after.extra.get("notes");
    assert!(notes_after.is_none());
    h.state_mut().select(Some(&rid));
    h.run();
    h.get_by_label("快捷笔记").click();
    h.run();
    type_text(&mut h, "将被取消");
    assert!(!h.state_mut().request_quit());
    assert!(
        h.state_mut()
            .run_for_agent(
                "insert.note",
                serde_json::json!({"topic":rid,"text":"覆盖"})
                    .as_object()
                    .unwrap()
            )
            .is_err()
    );
    h.get_by_label("取消笔记").click();
    h.run();
    assert!(
        !doc(&h)
            .topic(doc(&h).find(&rid).unwrap())
            .unwrap()
            .extra
            .contains_key("notes")
    );
}

#[test]
fn floating_toolbar_desktop() {
    let mut h = harness();

    // 打开设置菜单，点击"浮动工具栏"
    h.get_by_label("浮动工具栏").click();
    h.run();

    // 切换到"再次点击"模式
    h.get_by_label("再次点击").click();
    h.run();
    assert_eq!(h.state().session().floating_toolbar_mode(), "reclick");

    // 首次点击中心主题 → 浮动条必须隐藏
    let p = center_of(&h, "中心主题");
    click_at(&mut h, p);
    assert!(h.query_by_label("快捷样式").is_none());

    // 间隔 40 帧后再次点击同一位置 → 浮动条出现
    for _ in 0..40 {
        h.step();
    }
    click_at(&mut h, p);
    assert!(h.query_by_label("快捷样式").is_some());

    // 点击空白区域 → 浮动条隐藏
    click_at(&mut h, Pos2::new(40., 120.));
    assert!(h.query_by_label("快捷样式").is_none());

    for _ in 0..40 {
        h.step();
    }
    for pressed in [true, false, true, false] {
        pointer(&mut h, p, pressed);
        h.step();
    }
    h.run();
    assert!(h.state().is_editing());
    assert!(h.query_by_label("快捷样式").is_none());
    press(&mut h, Key::Escape);
    assert!(h.query_by_label("快捷样式").is_none());

    // 菜单切到"从不"：点 p 两次（间隔 40 帧）始终隐藏，但选中态保留
    h.get_by_label("浮动工具栏").click();
    h.run();
    h.get_by_label("从不").click();
    h.run();

    click_at(&mut h, p);
    for _ in 0..40 {
        h.step();
    }
    click_at(&mut h, p);
    assert!(h.query_by_label("快捷样式").is_none());
    assert!(h.state().selected().is_some());

    // 菜单切到"始终"：立即显示
    h.get_by_label("浮动工具栏").click();
    h.run();
    h.get_by_label("始终").click();
    h.run();
    assert!(h.query_by_label("快捷样式").is_some());
}

#[test]
fn desktop_copy_style_shortcut_survives_new_tab() {
    let mut h = harness();
    build_small_tree(&mut h);
    let b = id_by_title(&h, "B");
    h.state_mut().select(Some(&b));
    h.run();
    assert!(!h.state().session().has_copied_style());
    press_with(&mut h, Modifiers::COMMAND | Modifiers::ALT, Key::C);
    assert!(h.state().session().has_copied_style());

    h.state_mut().perform(Action::NewTab);
    h.run();
    assert_eq!(h.state().session().tab_index(), 1);
    assert!(h.state().session().has_copied_style());
}

#[test]
fn paste_style_shortcut() {
    let mut h = harness();
    build_small_tree(&mut h);
    let a = id_by_title(&h, "A");
    let b = id_by_title(&h, "B");
    h.state_mut().select(Some(&a));
    h.run();
    h.state_mut().perform(Action::Bold);
    press_with(&mut h, Modifiers::COMMAND | Modifiers::ALT, Key::C);
    h.state_mut().select(Some(&b));
    h.run();
    press_with(&mut h, Modifiers::COMMAND | Modifiers::ALT, Key::V);
    let d = doc(&h);
    let key = d.find(&b).unwrap();
    assert_eq!(
        d.topic(key).unwrap().extra["style"]["properties"]["fo:font-weight"],
        "bold"
    );
    h.state_mut().perform(Action::Undo);
    assert!(!doc(&h).topic(key).unwrap().extra.contains_key("style"));
    h.state_mut().perform(Action::SelectAll);
    h.run();
    assert!(h.state().selection_count() > 1);
    h.state_mut().perform(Action::PasteStyle);
    let d = doc(&h);
    for k in d.walk(d.sheets()[0].root) {
        assert_eq!(
            d.topic(k).unwrap().extra["style"]["properties"]["fo:font-weight"],
            "bold"
        );
    }
    h.state_mut().perform(Action::Undo);
    assert!(!doc(&h).topic(key).unwrap().extra.contains_key("style"));
}

#[test]
fn desktop_update_same_level() {
    let mut h = harness();
    build_small_tree(&mut h);
    let a = id_by_title(&h, "A");
    let b = id_by_title(&h, "B");

    h.state_mut().select(Some(&a));
    h.run();
    h.state_mut().perform(Action::Bold);

    // A 变粗体
    assert_eq!(
        doc(&h).topic(doc(&h).find(&a).unwrap()).unwrap().extra["style"]["properties"]["fo:font-weight"],
        "bold"
    );

    // 同层更新 → B 也变粗体
    h.state_mut().perform(Action::UpdateSameLevel);
    assert_eq!(
        doc(&h).topic(doc(&h).find(&b).unwrap()).unwrap().extra["style"]["properties"]["fo:font-weight"],
        "bold"
    );

    // 撤销后 B 无 style
    h.state_mut().perform(Action::Undo);
    assert!(
        !doc(&h)
            .topic(doc(&h).find(&b).unwrap())
            .unwrap()
            .extra
            .contains_key("style")
    );
}

#[test]
fn update_same_type_desktop() {
    let mut h = harness();
    build_small_tree(&mut h);
    let a = id_by_title(&h, "A");
    let b = id_by_title(&h, "B");
    let a1 = id_by_title(&h, "A1");
    h.state_mut().select(Some(&a));
    h.run();
    h.state_mut().perform(Action::Bold);
    assert_eq!(
        doc(&h).topic(doc(&h).find(&a).unwrap()).unwrap().extra["style"]["properties"]["fo:font-weight"],
        "bold"
    );

    h.run();
    press_with(&mut h, Modifiers::COMMAND | Modifiers::ALT, Key::U);
    assert_eq!(
        doc(&h).topic(doc(&h).find(&b).unwrap()).unwrap().extra["style"]["properties"]["fo:font-weight"],
        "bold"
    );
    assert!(
        !doc(&h)
            .topic(doc(&h).find(&a1).unwrap())
            .unwrap()
            .extra
            .contains_key("style")
    );
    h.state_mut().perform(Action::Undo);
    assert!(
        !doc(&h)
            .topic(doc(&h).find(&b).unwrap())
            .unwrap()
            .extra
            .contains_key("style")
    );
}

#[test]
fn update_subtopics_desktop() {
    let mut h = harness();
    build_small_tree(&mut h);
    let a = id_by_title(&h, "A");
    h.state_mut().select(Some(&a));
    h.run();
    h.state_mut().perform(Action::Bold);
    h.state_mut().perform(Action::UpdateSubtopics);
    let a1 = id_by_title(&h, "A1");
    let b = id_by_title(&h, "B");
    let props =
        doc(&h).topic(doc(&h).find(&a1).unwrap()).unwrap().extra["style"]["properties"].clone();
    assert_eq!(props["fo:font-weight"], "bold");
    assert!(
        !doc(&h)
            .topic(doc(&h).find(&b).unwrap())
            .unwrap()
            .extra
            .contains_key("style")
    );
    h.state_mut().perform(Action::Undo);
    assert!(
        !doc(&h)
            .topic(doc(&h).find(&a1).unwrap())
            .unwrap()
            .extra
            .contains_key("style")
    );
}

#[test]
fn copy_event_triggers_clipboard() {
    let mut h = harness();

    // 全选后触发复制事件
    h.state_mut().perform(Action::SelectAll);
    h.run();
    h.event(egui::Event::Copy);
    h.run();

    assert!(h.state().session().has_copied_topics());
}

#[test]
fn copy_event_not_stolen_during_edit() {
    let mut h = harness();

    // 进入编辑模式
    let root = root_id(&h);
    h.state_mut().select(Some(&root));
    h.run();
    h.state_mut().perform(Action::StartEdit);
    h.run();

    // 编辑中触发 Copy 事件，不应抢占（剪贴板不更新）
    assert!(h.state().is_typing());
    let before = h.state().session().has_copied_topics();
    h.event(egui::Event::Copy);
    h.run();

    // 编辑中事件不抢：剪贴板状态不变
    assert_eq!(
        h.state().session().has_copied_topics(),
        before,
        "编辑中 Copy 事件不应抢占剪贴板"
    );
}

#[test]
fn desktop_paste_uses_internal_snapshot_only() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.event(egui::Event::Copy);
    h.run();
    let a = id_by_title(&h, "A");
    h.state_mut().select(Some(&a));
    // 此时内部剪贴板已有 B

    h.event(egui::Event::Paste("外部".into()));
    h.run();

    assert_eq!(children_of(&h, "A"), vec!["A1", "B"]);
}

#[test]
fn desktop_paste_during_edit() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.event(egui::Event::Copy);
    h.run();
    let a = id_by_title(&h, "A");
    h.state_mut().select(Some(&a));
    // 此时内部剪贴板已有 B

    h.state_mut().perform(Action::StartEdit);
    h.run();

    h.event(egui::Event::Paste("外部".into()));
    h.run();

    assert_eq!(children_of(&h, "A"), vec!["A1"]);
}

#[test]
fn desktop_cut_selects_next_sibling() {
    let mut h = harness();
    build_small_tree(&mut h);
    let a = id_by_title(&h, "A");
    let b = id_by_title(&h, "B");

    h.state_mut().select(Some(&a));
    h.run();
    h.event(egui::Event::Cut);
    h.run();

    assert_eq!(children_of(&h, "中心主题"), ["B"]);
    assert_eq!(h.state().selected(), Some(b.as_str()));
    assert!(h.state().session().has_copied_topics());
}

#[test]
fn desktop_cut_during_edit_does_not_steal() {
    let mut h = harness();
    build_small_tree(&mut h);
    let a = id_by_title(&h, "A");

    h.state_mut().select(Some(&a));
    h.run();
    h.state_mut().perform(Action::StartEdit);
    h.run();

    h.event(egui::Event::Cut);
    h.run();

    press_with(&mut h, Modifiers::COMMAND, Key::X);
    assert!(h.state().is_typing());
    assert_eq!(children_of(&h, "中心主题"), ["A", "B"]);
    assert!(!h.state().session().has_copied_topics());
}

#[test]
fn desktop_cut_shortcut_then_undo_keeps_subtree_for_paste() {
    let mut h = harness();
    build_small_tree(&mut h);
    let a = id_by_title(&h, "A");
    h.state_mut().select(Some(&a));
    h.run();
    press_with(&mut h, Modifiers::COMMAND, Key::X);
    assert_eq!(children_of(&h, "中心主题"), ["B"]);
    press_with(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(children_of(&h, "中心主题"), ["A", "B"]);
    let b = id_by_title(&h, "B");
    h.state_mut().select(Some(&b));
    h.state_mut().perform(Action::Paste);
    h.run();
    assert_eq!(children_of(&h, "B"), ["A"]);
}

#[test]
fn desktop_keep_text_only_clears_labels_and_href() {
    let mut h = harness();

    // 打开含未知字段的合成文件
    h.state_mut().perform(Action::OpenPath(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/synthetic/unknown-fields.xmind"),
    ));
    h.run();

    // 选中"讲稿"主题
    let id = id_by_title(&h, "讲稿");
    h.state_mut().select(Some(&id));
    h.run();

    // 操作前：讲稿有 labels 与 href
    let topic_before = doc(&h).topic(doc(&h).find(&id).unwrap()).unwrap();
    assert!(topic_before.extra.contains_key("labels"));
    assert!(topic_before.extra.contains_key("href"));
    let before = doc(&h).clone();
    press_with(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::Minus);
    let topic_after = doc(&h).topic(doc(&h).find(&id).unwrap()).unwrap();
    assert!(!topic_after.extra.contains_key("labels"));
    assert!(!topic_after.extra.contains_key("href"));
    h.state_mut().perform(Action::Undo);
    h.run();
    assert!(doc(&h).content_eq(&before));
    // 讲稿在折叠分支下，改在可见且有标记的父主题上验证编辑焦点。
    let visible = id_by_title(&h, "内容");
    h.state_mut().select(Some(&visible));
    h.run();
    h.state_mut().perform(Action::StartEdit);
    h.run();
    assert!(h.state().is_typing());
    press_with(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::Minus);
    assert!(h.state().is_typing());
    assert!(doc(&h).content_eq(&before));
}

#[test]
fn desktop_keep_text_only_handles_multiple_topics_in_one_edit() {
    let mut h = harness();
    build_small_tree(&mut h);
    let ids = [id_by_title(&h, "A"), id_by_title(&h, "B")];
    for id in &ids {
        h.state_mut()
            .run_for_agent(
                "insert.marker",
                serde_json::json!({"topic":id,"marker":"priority-1"})
                    .as_object()
                    .unwrap(),
            )
            .unwrap();
    }
    h.run();
    let before = doc(&h).clone();
    h.state_mut().perform(Action::SelectAll);
    h.run();
    h.state_mut().perform(Action::KeepTextOnly);
    h.run();
    for id in &ids {
        assert!(
            !doc(&h)
                .topic(doc(&h).find(id).unwrap())
                .unwrap()
                .extra
                .contains_key("markers")
        );
    }
    h.state_mut().perform(Action::Undo);
    assert!(doc(&h).content_eq(&before));
}

#[test]
fn add_floating_from_insert_menu_undo_and_redo() {
    let mut h = harness();
    let before = doc(&h).live_count();
    h.get_by_label("插入").click();
    h.run();
    h.get_by_label_contains("自由主题").click();
    h.run();
    assert!(h.state().is_editing());
    press(&mut h, Key::Enter);
    let pos = center_of(&h, "自由主题");
    assert!(pos.distance(center_of(&h, "中心主题")) > 60.0);

    let action = Action::Undo;
    h.state_mut().perform(action);
    h.run();
    assert_eq!(doc(&h).live_count(), before);

    let action = Action::Redo;
    h.state_mut().perform(action);
    h.run();
    assert_eq!(doc(&h).live_count(), before + 1);
}

#[test]
fn add_floating_double_click_after_zoom_and_pan() {
    let mut h = harness();
    h.state_mut().perform(Action::ZoomIn);
    h.run();
    let center_pos = center_of(&h, "中心主题");
    h.hover_at(center_pos);
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(35., 25.),
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    });
    // 等待滚轮的平滑滚动结束，再按最终视口坐标双击。
    h.run_steps(20);
    h.run();
    assert!(h.state().view().zoom > 1.0);
    assert!(h.state().view().pan != egui::Vec2::ZERO);

    let at = center_of(&h, "中心主题") + egui::vec2(-170., -140.);
    h.hover_at(at);
    for pressed in [true, false, true, false] {
        pointer(&mut h, at, pressed);
        h.step();
    }
    h.run();
    assert!(h.state().is_editing());

    let actual = center_of(&h, "自由主题");
    let expected = at;
    assert!((actual.x - expected.x).abs() < 1.0);
    assert!((actual.y - expected.y).abs() < 1.0);

    press(&mut h, Key::Enter);

    h.state_mut().select(None);
    h.run();
    click_at(&mut h, at);
    assert_eq!(
        h.state().selected(),
        Some(id_by_title(&h, "自由主题").as_str())
    );
}

#[test]
fn floating_real_branch() {
    let mut h = harness();
    h.state_mut().perform(Action::OpenPath(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/xmindparser-zen-attachment-callout.xmind"),
    ));
    h.run();

    let doc = doc(&h);
    let sheet = &doc.sheets()[0];
    let root = sheet.root;

    let root_topic = doc.topic(root).unwrap();
    let aux = root_topic.aux();
    let detached_group = aux
        .iter()
        .find(|g| g.kind == "detached")
        .expect("应有 detached 组");
    let floating_key = &detached_group.items[0];

    let layout = h.state().layout().unwrap();

    let (floating_idx, floating_node) = layout
        .nodes
        .iter()
        .enumerate()
        .find(|(_, node)| node.topic == *floating_key)
        .expect("布局中应有自由主题节点");

    assert!(floating_node.parent.is_none());
    let anchor_x = floating_node.rect.x + floating_node.rect.w / 2.0;
    assert!((anchor_x + 44.5).abs() < 0.01);
    assert!((floating_node.rect.center_y() - 195.75).abs() < 0.01);
    assert!(!layout.links.iter().any(|link| link.node == floating_idx));
    let children: Vec<_> = layout
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.parent == Some(floating_idx))
        .collect();
    assert_eq!(children.len(), 3);
    for (index, node) in children {
        assert!(node.rect.right() < floating_node.rect.x);
        assert!(layout.links.iter().any(|link| link.node == index));
        assert!(layout.bounds.x <= node.rect.x);
    }
}

#[test]
fn add_floating_context_menu_uses_blank_click_position_on_current_sheet() {
    let mut h = harness();
    h.state_mut().perform(Action::AddSheet);
    h.run();
    let at = h.state().topic_screen_rect(&root_id(&h)).unwrap().center() + egui::vec2(-130., -115.);
    h.hover_at(at);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.run();
    }
    h.get_by_label("插入自由主题").click();
    h.run();
    assert!(h.state().is_editing());
    assert!(center_of(&h, "自由主题").distance(at) < 1.0);
    let key = doc(&h).find(h.state().selected().unwrap()).unwrap();
    assert_eq!(doc(&h).sheet_of(key), Some(1));
}

/// 桌面窗口对齐测试辅助：创建两个不同宽高自由主题，验证对齐后 edge 一致及 undo 还原。
fn check_window_alignment(action: Action, edge: fn(mm_layout::Rect) -> f32) {
    let mut h = harness();
    let title1 = "LongFloatingWindowTitle";
    let title2 = "Short\nMultiLine";
    h.state_mut()
        .run_for_agent(
            "topic.addFloating",
            serde_json::json!({"title": title1, "x": 10.0, "y": 20.0})
                .as_object()
                .unwrap(),
        )
        .unwrap();
    h.state_mut()
        .run_for_agent(
            "topic.addFloating",
            serde_json::json!({"title": title2, "x": 200.0, "y": 150.0})
                .as_object()
                .unwrap(),
        )
        .unwrap();
    h.run();
    h.state_mut().perform(Action::SelectFloating);
    h.run();
    let before = doc(&h).clone();
    // 菜单中存在该动作且可用
    assert!(
        h.state()
            .menus()
            .iter()
            .flat_map(|m| m.entries())
            .any(|e| e.action == action && e.enabled)
    );
    h.state_mut().perform(action);
    h.run();
    // 跳过根节点，取两个自由主题比较 edge 一致
    let nodes = &h.state().layout().unwrap().nodes;
    let floats: Vec<_> = nodes.iter().skip(1).collect();
    assert_eq!(floats.len(), 2);
    assert_ne!(floats[0].rect.w, floats[1].rect.w);
    assert_ne!(floats[0].rect.h, floats[1].rect.h);
    let e0 = edge(floats[0].rect);
    let e1 = edge(floats[1].rect);
    assert!((e0 - e1).abs() < 0.01);
    // undo 还原
    h.state_mut().perform(Action::Undo);
    assert!(doc(&h).content_eq(&before));
}

#[test]
fn align_left_uses_window_layout() {
    check_window_alignment(Action::AlignLeft, |r| r.x);
}

#[test]
fn align_center_uses_window_layout() {
    check_window_alignment(Action::AlignCenter, |r| r.x + r.w / 2.0);
}

#[test]
fn align_right_uses_window_layout() {
    check_window_alignment(Action::AlignRight, |r| r.right());
}

#[test]
fn align_top_uses_window_layout() {
    check_window_alignment(Action::AlignTop, |r| r.y);
}

#[test]
fn align_middle_uses_window_layout() {
    check_window_alignment(Action::AlignMiddle, |r| r.center_y());
}

#[test]
fn align_bottom_uses_window_layout() {
    check_window_alignment(Action::AlignBottom, |r| r.bottom());
}

fn check_window_distribution(
    action: Action,
    start: fn(mm_layout::Rect) -> f32,
    end: fn(mm_layout::Rect) -> f32,
) {
    let mut h = harness();
    for (i, (v, title)) in [
        (-350.0, "甲"),
        (-185.0, "很长的标题\n第二行"),
        (330.0, "丙丙丙\n第二行\n第三行"),
    ]
    .into_iter()
    .enumerate()
    {
        h.state_mut()
            .run_for_agent(
                "topic.addFloating",
                serde_json::json!({"title": title, "x": v, "y": v})
                    .as_object()
                    .unwrap(),
            )
            .unwrap();
        h.run();
        if i > 0 {
            h.state_mut().perform(Action::SelectFloating);
            h.run();
            let enabled = h
                .state()
                .menus()
                .iter()
                .flat_map(|m| m.entries())
                .find(|e| e.action == action)
                .unwrap()
                .enabled;
            assert_eq!(enabled, i == 2);
        }
    }
    // 快照
    let before = doc(&h).clone();

    // 执行分布
    h.state_mut().perform(action);
    h.run();

    // 取各节点矩形，按 start 排序
    let mut rects: Vec<mm_layout::Rect> = h
        .state()
        .layout()
        .unwrap()
        .nodes
        .iter()
        .skip(1)
        .map(|n| n.rect)
        .collect();
    assert_eq!(rects.len(), 3);
    rects.sort_by(|a, b| start(*a).total_cmp(&start(*b)));

    // 验证相邻间距差小于 0.01
    let gap0 = start(rects[1]) - end(rects[0]);
    let gap1 = start(rects[2]) - end(rects[1]);
    assert!(
        (gap0 - gap1).abs() < 0.01,
        "间距差过大: gap0={gap0}, gap1={gap1}"
    );

    // 验证不同宽高
    assert_ne!(rects[0].w, rects[1].w);
    assert_ne!(rects[0].h, rects[1].h);
    // 撤销后恢复
    h.state_mut().perform(Action::Undo);
    h.run();
    assert!(doc(&h).content_eq(&before), "撤销后应恢复原始文档");
}

#[test]
fn test_distribute_h() {
    check_window_distribution(
        Action::DistributeH,
        |r: mm_layout::Rect| r.x,
        |r: mm_layout::Rect| r.right(),
    );
}

#[test]
fn test_distribute_v() {
    check_window_distribution(Action::DistributeV, |r| r.y, |r| r.bottom());
}

#[test]
fn test_desktop_floating_drag() {
    let mut h = harness();
    h.state_mut().perform(Action::ZoomIn);
    h.run();

    h.state_mut()
        .run_for_agent(
            "topic.addFloating",
            serde_json::json!({"x": -120, "y": -100, "title": "甲"})
                .as_object()
                .unwrap(),
        )
        .unwrap();

    h.run();
    let blank = center_of(&h, "中心主题") + egui::vec2(140.0, 150.0);
    drag_canvas(
        &mut h,
        blank,
        blank + egui::vec2(25.0, 15.0),
        Modifiers::NONE,
    );
    assert!(h.state().view().zoom > 1.0);
    assert_ne!(h.state().view().pan, egui::Vec2::ZERO);
    let before = center_of(&h, "甲");
    let from = Pos2::new(before.x + 5.0, before.y + 5.0);
    let to = Pos2::new(before.x + 55.0, before.y + 45.0);
    drag_canvas(&mut h, from, to, Modifiers::NONE);

    let after = center_of(&h, "甲");
    assert!((after.x - before.x - 50.0).abs() < 2.0);
    assert!((after.y - before.y - 40.0).abs() < 2.0);

    h.state_mut().perform(Action::Undo);
    h.run();

    let restored = center_of(&h, "甲");
    assert!((restored.x - before.x).abs() < 1.0);
    assert!((restored.y - before.y).abs() < 1.0);
}

#[test]
fn smart_guideline_floating_drag() {
    let mut h = harness();
    h.state_mut()
        .run_for_agent(
            "topic.addFloating",
            serde_json::json!({"x": -120, "y": -100, "title": "甲"})
                .as_object()
                .unwrap(),
        )
        .unwrap();
    h.run();

    let center = center_of(&h, "中心主题");
    let float = center_of(&h, "甲");

    // 只检查贯穿两个主题的竖线
    h.hover_at(float);
    h.run();
    let has_line = |h: &Harness<'_, App>| {
        h.output().shapes.iter().any(|e| {
            matches!(&e.shape,
                egui::Shape::LineSegment { points, .. }
                if (points[0].x - center.x).abs() < 0.5
                    && (points[1].x - center.x).abs() < 0.5
                    && points[0].y <= center.y-140.0 && points[1].y >= center.y
            )
        })
    };

    let target = egui::pos2(center.x + 2.0, center.y - 140.0);
    for enabled in [true, false] {
        h.hover_at(float);
        h.run();
        assert!(!has_line(&h));
        pointer(&mut h, float, true);
        h.run();
        h.hover_at(target);
        h.run();
        assert_eq!(has_line(&h), enabled);
        assert_eq!(center_of(&h, "甲"), float);
        pointer(&mut h, target, false);
        h.run();
        assert!(!has_line(&h));
        assert!(center_of(&h, "甲").distance(target) < 0.5);
        h.state_mut().perform(Action::Undo);
        h.run();
        assert_eq!(center_of(&h, "甲"), float);
        h.state_mut().perform(Action::ToggleGuideline);
        h.run();
    }
}

#[test]
fn test_pref_guideline_desktop() {
    let mut h = harness();

    // ToggleGuideline 切当前页临时开关
    h.state_mut().perform(Action::ToggleGuideline);
    h.run();
    assert!(!h.state().session().show_guideline());

    // ToggleAlwaysGuideline 切偏好，两者互不覆盖
    h.state_mut().perform(Action::ToggleAlwaysGuideline);
    h.run();
    let after_always = h.state().session().show_guideline();
    // 偏好打开后 show_guideline 必为 true（逻辑或）
    assert!(after_always);

    assert!(!h.state().session().view().smart_guideline);
    assert!(
        h.state()
            .menus()
            .iter()
            .flat_map(|m| m.entries())
            .any(|e| e.action.command() == Some("topic.smartGuideline") && !e.enabled)
    );
    h.state_mut().perform(Action::ToggleAlwaysGuideline);
    h.run();
    assert!(!h.state().session().show_guideline());
    // 菜单项存在
    let found = h
        .state()
        .menus()
        .iter()
        .flat_map(|m| m.entries())
        .any(|e| e.action.command() == Some("pref.guideline"));
    assert!(found);
}

#[test]
fn test_font_size_up_shortcut() {
    let mut h = harness();
    build_small_tree(&mut h);
    let a = id_by_title(&h, "A");
    h.state_mut().select(Some(&a));
    h.run();
    assert_eq!(own_style(&h, "A", "fo:font-size"), None);
    press_with(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::Period);
    assert_eq!(own_style(&h, "A", "fo:font-size"), Some("17pt".to_string()));
    assert_eq!(h.state().selected(), Some(a.as_str()));
    press_with(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(own_style(&h, "A", "fo:font-size"), None);
}

#[test]
fn font_size_down_shortcut() {
    let mut h = harness();
    build_small_tree(&mut h);
    let a = id_by_title(&h, "A");
    h.state_mut().select(Some(&a));
    h.run();
    press_with(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::Comma);
    assert_eq!(own_style(&h, "A", "fo:font-size"), Some("15pt".to_string()));
    assert_eq!(h.state().selected(), Some(a.as_str()));
    press_with(&mut h, Modifiers::COMMAND, Key::Z);
    assert!(own_style(&h, "A", "fo:font-size").is_none());
}

#[test]
fn move_left_shortcut() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().select(None);
    h.run();
    pick(&mut h, "画布结构", "组织结构图（向下）");
    let id = id_by_title(&h, "B");
    h.state_mut().select(Some(&id));
    h.run();
    press_with(&mut h, Modifiers::ALT, Key::ArrowLeft);
    assert_eq!(children_of(&h, "中心主题"), ["B", "A"]);
    assert_eq!(h.state().selected(), Some(id.as_str()));
    h.state_mut().perform(Action::Undo);
    h.run();
    assert_eq!(children_of(&h, "中心主题"), ["A", "B"]);
}

#[test]
fn move_right_shortcut() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().select(None);
    h.run();
    pick(&mut h, "画布结构", "组织结构图（向下）");
    let id = id_by_title(&h, "A");
    h.state_mut().select(Some(&id));
    h.run();
    let ax = center_of(&h, "A").x;
    let bx = center_of(&h, "B").x;
    assert!(ax < bx);
    press_with(&mut h, Modifiers::ALT, Key::ArrowRight);
    assert_eq!(children_of(&h, "中心主题"), ["B", "A"]);
    assert!(center_of(&h, "A").x > ax);
    assert!(center_of(&h, "B").x < bx);
    assert!(center_of(&h, "B").x < center_of(&h, "A").x);
    assert_eq!(h.state().selected(), Some(id.as_str()));
    press_with(&mut h, Modifiers::ALT, Key::ArrowRight);
    assert_eq!(children_of(&h, "中心主题"), ["B", "A"]);
    press_with(&mut h, Modifiers::ALT, Key::ArrowLeft);
    assert_eq!(children_of(&h, "中心主题"), ["A", "B"]);
    h.state_mut().perform(Action::Undo);
    h.run();
    assert_eq!(children_of(&h, "中心主题"), ["B", "A"]);
}

#[test]
fn copy_sheet_keeps_active() {
    let mut h = harness();
    h.state_mut().perform(Action::AddSheet);
    h.run();
    h.state_mut().perform(Action::CopySheet(0));
    h.run();
    assert_eq!(h.state().sheet(), 1);
    assert!(h.state().session().has_copied_sheet());

    let result = h
        .state_mut()
        .run_for_agent("sheet.copy", serde_json::json!({}).as_object().unwrap())
        .unwrap();
    assert_eq!(result["id"], doc(&h).sheets()[1].id);
    assert_eq!(doc(&h).sheets().len(), 2);
}

#[test]
fn paste_sheet_desktop() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::CopySheet(0));
    h.state_mut().perform(Action::AddSheet);
    let old_second = doc(&h).sheets()[1].id.clone();
    let old_root = root_id(&h);
    h.state_mut().select(Some(&old_root));
    h.state_mut().perform(Action::PasteSheet(0));
    assert_eq!(h.state().selected(), None);
    h.run();
    assert_eq!(h.state().sheet(), 1);
    assert_eq!(doc(&h).sheets().len(), 3);
    assert_eq!(doc(&h).sheets()[2].id, old_second);
    h.state_mut().perform(Action::Undo);
    h.run();
    assert_eq!(h.state().sheet(), 0);
    h.state_mut().perform(Action::SwitchSheet(1));
    let result = h
        .state_mut()
        .run_for_agent("sheet.paste", serde_json::json!({}).as_object().unwrap())
        .unwrap();
    assert_eq!(result["sheetIndex"], 2);
    assert_eq!(h.state().sheet(), 2);
}

#[test]
fn balance_panel() {
    fn right(h: &Harness<'_, App>) -> usize {
        let layout = h.state().layout().unwrap();
        let root_x = layout.nodes[0].rect.x;
        layout
            .nodes
            .iter()
            .filter(|nd| nd.parent == Some(0) && nd.rect.x > root_x)
            .count()
    }
    let mut h = harness();
    h.state_mut().perform(Action::OpenPath(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/embed-viewer-test-1.xmind"),
    ));
    h.run();
    h.state_mut().perform(Action::MapPanel);
    h.run();
    assert_eq!(right(&h), 3);
    h.get_by_label("自动左右平衡").click();
    h.run();
    assert_eq!(right(&h), 2);
    press_with(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(right(&h), 3);
}

#[test]
fn drag_right_count() {
    let mut h = harness();
    build_small_tree(&mut h);
    // 两个短分支自动分侧时都在右边，先固定一左一右。
    h.state_mut()
        .run_for_agent(
            "structure.unbalancedRightCount",
            serde_json::json!({"count":1}).as_object().unwrap(),
        )
        .unwrap();
    h.run();

    let root = center_of(&h, "中心主题");
    let b = center_of(&h, "B");
    assert!(b.x < root.x);
    assert_eq!(children_of(&h, "中心主题"), ["A", "B"]);
    drag_canvas(&mut h, b, root + egui::vec2(160.0, 160.0), Modifiers::NONE);
    let b2 = center_of(&h, "B");
    assert!(b2.x > root.x);
    press_with(&mut h, Modifiers::COMMAND, Key::Z);
    let b3 = center_of(&h, "B");
    assert!(b3.x < root.x);
    let a = center_of(&h, "A");
    drag_canvas(&mut h, a, root + egui::vec2(-160.0, 160.0), Modifiers::NONE);
    assert!(center_of(&h, "A").x < root.x);
    assert!(center_of(&h, "A1").x < root.x);
    assert_eq!(children_of(&h, "中心主题"), ["A", "B"]);
}

#[test]
fn right_count_and_balance_follow_active_sheet() {
    let mut h = harness();
    h.state_mut().perform(Action::OpenPath(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/sdk-swift-example0-two-sheets-image.xmind"),
    ));
    h.run();
    h.state_mut().perform(Action::SwitchSheet(1));
    h.run();
    for (command, args, expected) in [
        (
            "structure.unbalancedRightCount",
            serde_json::json!({"count":1}),
            1,
        ),
        ("map.balance", serde_json::json!({"enabled":true}), 2),
        ("map.balance", serde_json::json!({"enabled":false}), 1),
    ] {
        let output = h
            .state_mut()
            .run_for_agent(command, args.as_object().unwrap())
            .unwrap();
        h.run();
        assert_eq!(output["sheetIndex"], 1);
        assert_eq!(h.state().sheet(), 1);
        let nodes = &h.state().layout().unwrap().nodes;
        assert_eq!(
            nodes
                .iter()
                .filter(|n| n.parent == Some(0) && n.rect.x > nodes[0].rect.x)
                .count(),
            expected
        );
    }
}

#[test]
fn preview_image_action() {
    let mut app = App::new(attachment_sample(), Box::new(FakeDialogs::default()));
    let id = "a5ffd21b-2fda-4dd4-8a64-6490a9aaa46d";
    app.select(Some(id));
    app.perform(Action::PreviewImage);
    let size = app.preview_size();
    assert!(size.is_some());
    let [w, h] = size.unwrap();
    assert!(w > 0 && h > 0);
    assert!(w <= 4096 && h <= 4096);
    // 确认 session 未被标脏
    assert!(!app.session().is_dirty());
}

#[test]
fn preview_image_no_selection() {
    let mut app = App::new(attachment_sample(), Box::new(FakeDialogs::default()));
    app.select(None);
    app.perform(Action::PreviewImage);
    assert!(app.preview_size().is_none());
}

#[test]
fn desktop_select_images() {
    let mut app = App::new(attachment_sample(), Box::new(FakeDialogs::default()));
    app.perform(Action::SelectImages);
    assert_eq!(app.selection_count(), 3);
    app.perform(Action::SwitchSheet(1));
    app.perform(Action::SelectImages);
    assert_eq!(app.selection_count(), 0);
}

#[test]
fn test_about_dialog() {
    let mut h = harness();
    h.state_mut().perform(Action::About);
    h.run();
    h.get_by_label("关闭关于").click();
    h.run();
    assert!(h.query_by_label("关闭关于").is_none());
    assert!(!h.state().session().is_dirty());
}

#[test]
fn test_window_list_desktop() {
    let mut h = harness();
    h.state_mut().perform(Action::NewTab);
    h.run();
    h.state_mut().perform(Action::WindowList);
    h.run();
    h.get_by_label("文件 1 · 未命名").click();
    h.run();
    assert_eq!(h.state().session().tab_index(), 0);
    assert!(h.query_by_label("关闭列表").is_none());
}

#[test]
fn test_marker_panel_cut_paste() {
    let mut h = harness_with(App::new(
        attachment_sample(),
        Box::new(FakeDialogs::default()),
    ));
    let a = id_by_title(&h, "makers topic");
    h.state_mut().select(Some(&a));
    h.run();
    h.get_by_label("标记").click();
    h.run();
    h.get_by_label("剪切 · priority-2").click();
    h.run();
    assert!(h.query_by_label("移除 · priority-2").is_none());
    h.get_by_label("粘贴标记").click();
    h.run();
    assert!(h.query_by_label("移除 · priority-2").is_some());
}

#[test]
fn test_recent_desktop() {
    let mut h = harness();
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/synthetic/unknown-fields.xmind");
    h.state_mut().perform(Action::OpenPath(p.clone()));
    h.run();
    h.state_mut().perform(Action::NewTab);
    h.run();
    h.state_mut().perform(Action::OpenRecent);
    h.run();
    h.get_by_label(p.to_str().unwrap()).click();
    h.run();
    assert_eq!(h.state().session().path(), Some(p.as_path()));
    assert!(h.query_by_label("关闭列表").is_none());
}

#[test]
fn test_clear_recent_desktop() {
    let mut h = harness();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/synthetic/unknown-fields.xmind");
    h.state_mut().perform(Action::OpenPath(path));
    h.run();
    h.state_mut().perform(Action::OpenRecent);
    h.run();
    h.get_by_label("清空最近打开").click();
    h.run();
    h.get_by_label("暂无最近文件");
    assert!(h.state().session().path().is_some());
}

#[test]
fn desktop_branch_only() {
    let mut h = harness();
    let r = root_id(&h);
    h.state_mut().select(Some(&r));
    press(&mut h, Key::Tab);
    type_text(&mut h, "甲");
    press(&mut h, Key::Enter);

    h.state_mut().perform(Action::ShowBranchOnly);
    h.run();
    assert_eq!(h.state().layout().unwrap().nodes.len(), 1);

    assert_eq!(
        h.state().layout().unwrap().nodes[0].topic,
        doc(&h).find(&id_by_title(&h, "甲")).unwrap()
    );
    // 即使取消选中，仍可恢复全部。
    h.state_mut().select(None);
    h.state_mut().perform(Action::ShowBranchOnly);
    h.run();
    assert_eq!(h.state().layout().unwrap().nodes.len(), 2);
}

#[test]
fn test_desktop_preferences() {
    let mut h = harness();
    h.state_mut().perform(Action::Preferences);
    h.run();
    h.get_by_label("深色").click();
    h.run();
    assert_eq!(h.state().session().appearance(), "dark");
    // 测试：点击"显示添加主题按钮"复选框后值发生变化
    let before = h.state().session().add_topic_button();
    h.get_by_label("显示添加主题按钮").click();
    h.run();
    let after = h.state().session().add_topic_button();
    assert_ne!(before, after);
    h.get_by_label("完成设置").click();
    h.run();
    assert!(h.query_by_label("完成设置").is_none());
}

#[test]
fn test_keys_dialog_interaction() {
    let mut h = harness();
    h.state_mut().perform(Action::KeyAssist);
    h.run();

    // 点击"大纲"切换分页
    h.get_by_label("大纲").click();
    h.run();

    // 大纲页应出现缩进
    h.get_by_label("缩进");
    h.run();

    // 点击关闭助手后对话框消失
    h.get_by_label("关闭助手").click();
    h.run();
    assert!(h.query_by_label("关闭助手").is_none());
}

#[test]
fn test_desktop_zoom() {
    let mut h = harness();
    h.state_mut().perform(Action::ZoomWindow);
    h.step();
    assert!(
        h.output().viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Maximized(true)))
    );
    h.input_mut()
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .maximized = Some(true);
    h.step();
    h.state_mut()
        .run_for_agent("window.zoom", &Default::default())
        .unwrap();
    h.step();
    assert!(
        h.output().viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Maximized(false)))
    );
}

#[test]
fn test_desktop_relationship_selection() {
    let mut h = harness();
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/real/xmind-converter-example-v8-relationships.xmind");
    h.state_mut().perform(Action::OpenPath(path));
    h.run();
    h.state_mut().perform(Action::SelectRelationships);
    h.run();
    h.get_by_label("已选联系 2");
    h.get_by_label("Team Sport").click();
    h.run();
    h.get_by_label("已选联系 1");
}

#[test]
fn test_desktop_edit_relationship() {
    let mut h = harness();
    h.state_mut().perform(Action::OpenPath(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/sdk-swift-example0-two-sheets-image.xmind"),
    ));
    h.run();
    h.state_mut().perform(Action::SelectRelationships);
    h.run();
    press(&mut h, Key::Space);
    h.run();
    type_text(&mut h, "新联系");
    h.run();
    h.get_by_label("确定修改联系").click();
    h.run();
    h.get_by_label("新联系");
}

/// 概要范围在画布上有真的拖动手柄：命中测试后拖到另一个子主题就改范围，走 summary.resize 命令，能撤销。
#[test]
fn summary_resize_canvas_handle_desktop() {
    let mut h = harness();
    h.state_mut().perform(Action::OpenPath(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/xmindparser-2026-clockwise-summary.xmind"),
    ));
    h.run();
    h.state_mut().perform(Action::SelectSummaries);
    h.run();
    h.state_mut().perform(Action::FitScreen);
    h.run();

    let id = "e26891e0-ccfe-4fd2-a17d-f87a84302dd4";
    let key = doc(&h).find(id).unwrap();
    let (_, _, start, end) = doc(&h).summary_range(key).unwrap();
    assert_eq!((start, end), (0, 2));

    // 手柄画在画布上：起点手柄在上，终点手柄在下，都在概要父主题的左侧。
    let (start_handle, end_handle) = h.state().summary_handle_screen_rects(id).unwrap();
    assert!(start_handle.center().y < end_handle.center().y);
    let parent = h
        .state()
        .topic_screen_rect("b802e9b4-5823-4959-aaf2-277960434259")
        .unwrap();
    assert!(start_handle.center().x < parent.left());

    // 把起点手柄拖到第二个子主题上：范围 (0,2) 变成 (1,2)。
    let second = h
        .state()
        .topic_screen_rect("4178f058-7c9e-407e-b97f-1387aeaf3bd3")
        .unwrap()
        .center();
    drag_canvas(&mut h, start_handle.center(), second, Modifiers::NONE);
    let key = doc(&h).find(id).unwrap();
    let (_, _, start, end) = doc(&h).summary_range(key).unwrap();
    assert_eq!(
        (start, end),
        (1, 2),
        "拖起点手柄应把概要起点改到第二个子主题"
    );
    assert_eq!(h.state().selected(), Some(id));

    h.state_mut().perform(Action::Undo);
    h.run();
    let key = doc(&h).find(id).unwrap();
    let (_, _, start, end) = doc(&h).summary_range(key).unwrap();
    assert_eq!((start, end), (0, 2), "摘要范围拖动可撤销");

    // 把终点手柄拖到第一个子主题上：范围 (0,2) 变成 (0,0)。
    let (_, end_handle) = h.state().summary_handle_screen_rects(id).unwrap();
    let first = h
        .state()
        .topic_screen_rect("84722f1f-8d30-48c2-b113-0f0f0a51a093")
        .unwrap()
        .center();
    drag_canvas(&mut h, end_handle.center(), first, Modifiers::NONE);
    let key = doc(&h).find(id).unwrap();
    let (_, _, start, end) = doc(&h).summary_range(key).unwrap();
    assert_eq!(
        (start, end),
        (0, 0),
        "拖终点手柄应把概要终点改到第一个子主题"
    );

    h.state_mut().perform(Action::Undo);
    h.run();
    let key = doc(&h).find(id).unwrap();
    let (_, _, start, end) = doc(&h).summary_range(key).unwrap();
    assert_eq!((start, end), (0, 2));
}

#[test]
fn summary_resize_desktop() {
    let mut h = harness();
    h.state_mut().perform(Action::OpenPath(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../corpus/real/xmindparser-2026-clockwise-summary.xmind"),
    ));
    h.run();
    h.state_mut().perform(Action::SelectSummaries);
    h.run();

    let r = h.get_by_label("概要起点").rect();
    drag_canvas(
        &mut h,
        r.left_center() + egui::vec2(6., 0.),
        r.center(),
        Modifiers::NONE,
    );

    let id = "e26891e0-ccfe-4fd2-a17d-f87a84302dd4";
    let end = doc(&h).summary_range(doc(&h).find(id).unwrap()).unwrap().2;
    assert_eq!(end, 1);

    h.state_mut().perform(Action::Undo);
    h.run();

    let end = doc(&h).summary_range(doc(&h).find(id).unwrap()).unwrap().2;
    assert_eq!(end, 0);
}

#[test]
fn desktop_rel_reset_points() {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/real/sdk-swift-example0-two-sheets-image.xmind");

    let mut h = harness();

    // 打开文件
    h.state_mut().perform(Action::OpenPath(path));
    h.run();

    // 选中 relationships 面板
    h.state_mut().perform(Action::SelectRelationships);
    h.run();

    // 点击"重设控制点"按钮
    h.get_by_label("重设控制点").click();
    h.run();

    // 核对 controlPoints 已被移除
    assert!(
        doc(&h).sheets()[0].extra["relationships"][0]
            .get("controlPoints")
            .is_none()
    );

    // Undo 恢复
    h.state_mut().perform(Action::Undo);
    h.run();
    assert!(
        doc(&h).sheets()[0].extra["relationships"][0]
            .get("controlPoints")
            .is_some()
    );
}

#[test]
fn test_desktop_minimize_all() {
    let mut h = harness();
    assert_eq!(Action::MinimizeAll.command(), Some("window.minimizeAll"));
    h.state_mut().perform(Action::NewTab);
    h.run();
    // 每个排队事件单独出帧，必须在按下当帧核对发出的窗口指令。
    let mods = Modifiers::ALT | Modifiers::COMMAND;
    h.event(egui::Event::ModifiersChanged(mods));
    h.step();
    h.event(egui::Event::Key {
        key: egui::Key::M,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers {
            alt: true,
            command: true,
            ..Default::default()
        },
    });
    h.step();
    let cmds = &h.output().viewport_output[&egui::ViewportId::ROOT].commands;
    assert_eq!(
        cmds.iter()
            .filter(|c| matches!(c, egui::ViewportCommand::Minimized(true)))
            .count(),
        1
    );
    assert!(h.state().session().tabs().all(|t| t.view().minimized));
    h.step();
    let cmds2 = &h.output().viewport_output[&egui::ViewportId::ROOT].commands;
    assert_eq!(
        cmds2
            .iter()
            .filter(|c| matches!(c, egui::ViewportCommand::Minimized(true)))
            .count(),
        0
    );
}

#[test]
fn bring_all_front_command_order() {
    let mut h = harness();
    h.state_mut().perform(Action::MinimizeAll);
    h.state_mut().perform(Action::BringAllFront);
    h.step();
    let cmds = &h.output().viewport_output[&egui::ViewportId::ROOT].commands;
    assert!(
        cmds.iter()
            .any(|c| matches!(c, egui::ViewportCommand::Minimized(false)))
    );
    assert!(
        cmds.iter()
            .any(|c| matches!(c, egui::ViewportCommand::Focus))
    );
    assert!(
        !cmds
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Minimized(true)))
    );
    assert!(
        cmds.iter()
            .position(|c| matches!(c, egui::ViewportCommand::Minimized(false)))
            .unwrap()
            < cmds
                .iter()
                .position(|c| matches!(c, egui::ViewportCommand::Focus))
                .unwrap()
    );
    // 下一帧不重复
    h.step();
    let cmds2 = &h.output().viewport_output[&egui::ViewportId::ROOT].commands;
    assert!(cmds2.is_empty());
    // 同帧先 run 再 MinimizeAll，最小化优先
    let mut h2 = harness();
    h2.state_mut()
        .run_for_agent("window.bringAllFront", &Default::default())
        .unwrap();
    h2.state_mut().perform(Action::MinimizeAll);
    h2.step();
    let cmds3 = &h2.output().viewport_output[&egui::ViewportId::ROOT].commands;
    assert!(
        !cmds3
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Focus))
    );
    assert!(
        cmds3
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Minimized(true)))
    );
}

#[test]
fn test_home_dialog_desktop() {
    let mut h = harness();
    h.state_mut().perform(Action::OpenHome);
    h.run();
    h.get_by_label("返回编辑").click();
    h.run();
    assert!(h.query_by_label("本地主页").is_none());
    // 再次打开主页，点最近文件，验证暂无最近文件
    h.state_mut()
        .run_for_agent("file.openHome", &Default::default())
        .unwrap();
    h.run();
    h.get_by_label("最近文件").click();
    h.run();
    assert!(h.query_by_label("暂无最近文件").is_some());
}

#[test]
fn open_home_unsaved_cancel_stays_dirty() {
    let mut h = harness();

    build_small_tree(&mut h);
    h.run();
    assert!(h.state().session().is_dirty());

    h.state_mut().perform(Action::OpenHome);
    h.run();

    h.get_by_label("新建导图").click();
    h.run();

    h.get_by_label("取消").click();
    h.run();

    assert!(h.state().session().is_dirty());

    assert_eq!(titles(&h).len(), 4);
    assert!(h.query_by_label("返回编辑").is_none());
}

#[test]
fn test_home_recent_desktop() {
    let mut h = harness();
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/synthetic/unknown-fields.xmind");

    h.state_mut().perform(Action::OpenPath(p.clone()));
    h.run();

    h.state_mut().perform(Action::NewTab);
    h.run();

    h.state_mut().perform(Action::OpenHome);
    h.run();

    h.get_by_label("最近文件").click();
    h.run();

    // 切到栅格
    h.get_by_label("栅格").click();
    h.run();

    // 点文件名验证路径
    h.get_by_label("unknown-fields.xmind").click();
    h.run();
    assert_eq!(h.state().session().path(), Some(p.as_path()));

    assert!(h.query_by_label("关闭列表").is_none());
}

#[test]
fn test_home_search_desktop() {
    let mut h = harness();
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/synthetic/unknown-fields.xmind");
    h.state_mut().perform(Action::OpenPath(p.clone()));
    h.run();

    h.state_mut()
        .run_for_agent(
            "home.search",
            serde_json::json!({"query": "zzzz"}).as_object().unwrap(),
        )
        .unwrap();
    h.run();

    h.get_by_label("未找到匹配项");
    assert!(h.query_by_label(p.to_str().unwrap()).is_none());

    // 点清除搜索恢复
    h.get_by_label("清除搜索").click();
    h.run();
    assert!(h.query_by_label(p.to_str().unwrap()).is_some());
}

#[test]
fn agent_grid_toggle_back_clears() {
    let mut h = harness();
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/synthetic/unknown-fields.xmind");
    h.state_mut().perform(Action::OpenPath(p.clone()));
    h.run();
    // 切到栅格
    h.state_mut()
        .run_for_agent(
            "home.recent",
            serde_json::json!({"grid":true}).as_object().unwrap(),
        )
        .unwrap();
    h.run();
    // 切回列表
    h.get_by_label("列表").click();
    h.run();
    h.get_by_label(p.to_str().unwrap());
    // 清空最近打开
    h.get_by_label("清空最近打开").click();
    h.run();
    // 断言：暂无最近文件
    h.get_by_label("暂无最近文件");
    assert!(h.query_by_label(p.to_str().unwrap()).is_none());
}

#[test]
fn test_home_search_recent_switch() {
    let mut h = harness();
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/synthetic/unknown-fields.xmind");
    h.state_mut().perform(Action::OpenPath(p.clone()));
    h.run();
    h.state_mut()
        .run_for_agent(
            "home.search",
            serde_json::json!({"query": "zzzz"}).as_object().unwrap(),
        )
        .unwrap();
    h.run();
    h.get_by_label("栅格").click();
    h.run();
    h.get_by_label("未找到匹配项");
    h.state_mut()
        .run_for_agent("home.recent", &Default::default())
        .unwrap();
    h.run();
    h.get_by_label(p.to_str().unwrap());
    assert!(h.query_by_label("清除搜索").is_none());
}

#[test]
fn desktop_legacy_warning_banner() {
    let mut h = harness();
    let sample = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/real/xmindparser-xmind8-pro-legacy.xmind");
    let full_warning = "旧版 XML 文件只允许原样另存。转换为新版格式后，旧版 8 可能无法打开。";

    // 打开旧版文件，横幅应显示完整警告
    h.state_mut().perform(Action::OpenPath(sample));
    h.run();
    h.get_by_label(full_warning);

    // 新建标签页后，当前标签无旧版文件，警告消失
    h.state_mut().perform(Action::NewTab);
    h.run();
    assert!(h.query_by_label(full_warning).is_none());

    // 切回前一标签，警告恢复
    h.state_mut().perform(Action::PrevTab);
    h.run();
    h.get_by_label(full_warning);
}

struct Reveal(std::sync::Arc<std::sync::Mutex<Vec<PathBuf>>>);

impl Dialogs for Reveal {
    fn reveal(&mut self, path: &std::path::Path) -> std::io::Result<()> {
        self.0.lock().unwrap().push(path.to_path_buf());
        Ok(())
    }
    fn open(&mut self) -> Option<PathBuf> {
        None
    }
    fn save(&mut self, _: &str, _: &str) -> Option<PathBuf> {
        None
    }
}

#[test]
fn test_desktop_reveal() {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/synthetic/unknown-fields.xmind");
    let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut h = harness_with(App::new(
        Session::open(&p).unwrap(),
        Box::new(Reveal(log.clone())),
    ));
    h.state_mut().perform(Action::OpenRecent);
    h.run();
    h.get_by_label("显示位置").click();
    h.run();
    assert_eq!(*log.lock().unwrap(), vec![std::path::absolute(&p).unwrap()]);
    assert_eq!(h.state().session().path(), Some(p.as_path()));
}

#[test]
fn reveal_boundary_and_recent() {
    let log = Arc::new(std::sync::Mutex::new(Vec::<PathBuf>::new()));
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/synthetic/unknown-fields.xmind");
    let mut h = harness_with(App::new(
        Session::open(&p).unwrap(),
        Box::new(Reveal(log.clone())),
    ));
    // 不在最近记录中的路径不能触发系统调用。
    assert!(
        h.state_mut()
            .run_for_agent(
                "home.openFolder",
                serde_json::json!({"path":"../其他.xmind"})
                    .as_object()
                    .unwrap()
            )
            .is_err()
    );
    assert!(log.lock().unwrap().is_empty());
    // 切换到栅格后仍使用完整路径。
    h.state_mut().perform(Action::OpenRecent);
    h.run();
    h.get_by_label("栅格").click();
    h.run();
    h.get_by_label("显示位置").click();
    h.run();
    let expected = std::path::absolute(&p).unwrap();
    assert_eq!(log.lock().unwrap().as_slice(), &[expected]);
}

#[test]
fn zen_toggle_desktop() {
    let mut h = harness();

    let sel_before = h.state().selected().map(str::to_owned);
    // 快捷键 Cmd+Alt+F 进入专注
    press_with(&mut h, Modifiers::COMMAND | Modifiers::ALT, Key::F);
    assert!(h.state().session().view().zen.is_some());
    assert!(h.state().session().view().full_screen);

    // 选择保留
    assert_eq!(h.state().selected(), sel_before.as_deref());

    // 退出专注按钮可见
    h.get_by_label("退出专注");

    // 通过 Action 退出
    h.state_mut().perform(Action::ToggleZen);
    h.run();
    assert!(h.state().session().view().zen.is_none());
    assert!(!h.state().session().view().full_screen);

    // 选择恢复
    assert_eq!(h.state().selected(), sel_before.as_deref());
}

#[test]
fn test_zen_appearance_desktop() {
    let mut h = harness();
    h.input_mut().system_theme = Some(egui::Theme::Light);
    h.run();
    assert_eq!(h.ctx.theme(), egui::Theme::Light);

    // 通过 Action 进入专注模式
    h.state_mut().perform(Action::ToggleZen);
    h.run();

    // 点击外观菜单中的"极简黑"按钮
    h.get_by_label("外观").click();
    h.run();
    h.get_by_label("极简黑").click();
    h.run();

    // 验证外观已切换为极简黑
    assert_eq!(
        h.state().session().view().zen_style,
        "black",
        "桌面端选择极简黑后 zen_style 应为 black"
    );
    assert_eq!(h.ctx.theme(), egui::Theme::Dark);
    h.state_mut().perform(Action::ToggleZen);
    h.run();
    assert_eq!(h.ctx.theme(), egui::Theme::Light);
    assert!(!h.state().session().is_dirty());
}

#[test]
fn test_zen_shortcuts_desktop() {
    let mut h = harness();
    h.state_mut().perform(Action::ToggleZen);
    h.run();
    h.get_by_label("快捷键").click();
    h.run();
    assert!(h.query_by_label("添加子主题").is_some());
    assert!(h.query_by_label("Tab").is_some());
    h.get_by_label("收起提示").click();
    h.run();
    assert!(h.query_by_label("收起提示").is_none());
    assert!(!h.state().session().view().zen_keys);
}

#[test]
fn desktop_zen_timer_button() {
    let mut h = harness();
    h.state_mut().perform(Action::ToggleZen);
    h.run();
    assert!(h.query_by_label("隐藏计时").is_some());

    h.get_by_label("隐藏计时").click();
    h.run();
    assert!(h.query_by_label("显示计时").is_some());
    assert!(!h.state().session().view().zen_timer);
}

#[test]
fn zen_marker_popover_desktop() {
    let mut h = harness();
    build_small_tree(&mut h);
    let a = id_by_title(&h, "A");
    h.state_mut().select(Some(&a));
    // 进入专注模式
    h.state_mut().perform(Action::ToggleZen);
    h.run();
    // 打开标记弹层
    h.get_by_label("标记").click();
    h.run();
    // 选择 priority-1 标记
    h.get_by_label("priority-1").click();
    h.run();
    // 验证标记已写入
    let d = doc(&h);
    let topic = d.topic(d.find(&a).unwrap()).unwrap();
    assert_eq!(topic.extra["markers"][0]["markerId"], "priority-1");
    // 撤销后标记消失
    h.state_mut().perform(Action::Undo);
    h.run();
    let d = doc(&h);
    let topic = d.topic(d.find(&a).unwrap()).unwrap();
    assert!(topic.extra.get("markers").is_none());
}

#[test]
fn test_zen_popover_desktop() {
    let mut h = harness();
    build_small_tree(&mut h);

    let a = id_by_title(&h, "A");
    h.state_mut().select(Some(&a));

    let original = own_style(&h, "A", "svg:fill");
    // 进入专注
    h.state_mut().perform(Action::ToggleZen);
    h.run();

    // 打开样式弹层
    h.get_by_label("样式").click();
    h.run();

    // 点击填充颜色
    h.get_by_label("填充颜色 #C0392B").click();
    h.run();

    assert_eq!(own_style(&h, "A", "svg:fill").as_deref(), Some("#C0392B"),);

    // 撤销恢复初值
    h.state_mut().perform(Action::Undo);
    h.run();

    assert_eq!(
        own_style(&h, "A", "svg:fill").as_deref(),
        original.as_deref(),
    );
}

#[test]
fn zen_popovers_without_selection() {
    let mut h = harness();
    h.state_mut().select(None);
    h.state_mut().perform(Action::ToggleZen);
    h.run();

    // 打开标记弹层
    h.get_by_label("标记").click();
    h.run();

    // 无选区时弹层显示提示文字
    h.get_by_label("请单选一个主题");

    assert!(h.query_by_label("priority-1").is_none());

    // 再次点击标记关闭弹层
    h.get_by_label("标记").click();
    h.run();

    assert!(h.state().session().view().zen_popup.is_none());
    h.get_by_label("样式").click();
    h.run();
    h.get_by_label("请单选一个主题");
    assert!(h.query_by_label("填充颜色 #C0392B").is_none());
    assert!(!h.state().session().is_dirty());
}

mod pitch;

mod raster;

mod relzone;

/// W8：菜单动作常量（Action 是 pub 枚举，测试直接构造）。
pub(crate) fn zone_tool_action() -> Action {
    Action::ZoneTool
}

pub(crate) fn undo_action() -> Action {
    Action::Undo
}
