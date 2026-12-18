use super::*;

#[test]
fn test_pitch_window() {
    let mut h = harness();
    build_small_tree(&mut h);
    let expected = titles(&h);
    // 树结构：根/A/A1/B 先序

    h.state_mut().perform(Action::PitchPresent);
    h.run();

    let pitch = h.state().session().view().pitch.as_ref().unwrap();
    assert_eq!(pitch.slides.len(), 4);
    assert!(pitch.full_screen);

    let titles: Vec<&str> = pitch.slides.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, expected);

    // 渲染窗口并点击退出按钮
    h.get_by_label("退出演说").click();
    h.run();

    assert!(h.state().session().view().pitch.is_none());
}

#[test]
fn test_pitch_windowed_desktop() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::PitchWindowed);
    h.run();
    let pitch = h.state().session().view().pitch.as_ref().unwrap();
    assert!(!pitch.full_screen);
    assert_eq!(pitch.slides.len(), 4);
    h.get_by_label("退出演说").click();
    h.run();
    assert!(h.state().session().view().pitch.is_none());
}
