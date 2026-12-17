use super::*;
fn blank_session() -> (Session, String) {
    let mut s = Session::blank();
    let root_id = root(&mut s, 0);
    (s, root_id)
}

#[test]
fn copy_single_root() {
    let (mut s, root_id) = blank_session();
    let result = ok(&mut s, "edit.copy", json!({"topic": [root_id]}));
    assert_eq!(result["roots"], json!([root_id]));
    assert!(!s.can_undo());
    assert!(!s.is_dirty());
    assert!(!Session::blank().has_copied_topics());
    assert_eq!(result["count"].as_u64().unwrap(), 1);
    assert!(s.has_copied_topics());
}

#[test]
fn copy_multiple_roots_reverse_order() {
    let (mut s, root_id) = blank_session();
    let child_a = add(&mut s, &root_id, "子题A");
    let child_b = add(&mut s, &root_id, "子题B");

    // 逆序多选
    let result = ok(&mut s, "edit.copy", json!({"topic": [child_b, child_a]}));
    assert_eq!(result["roots"], json!([child_a, child_b]));
    assert_eq!(result["count"].as_u64().unwrap(), 2);
}

#[test]
fn copy_ancestor_descendant_no_duplicate() {
    let (mut s, root_id) = blank_session();
    let child = add(&mut s, &root_id, "子题");
    let grandchild = add(&mut s, &child, "孙题");

    // 同时选祖孙：父已收则自动收子，不重复
    let result = ok(&mut s, "edit.copy", json!({"topic": [grandchild, root_id]}));
    // 根只有 root_id（child 和 grandchild 的祖先在选区内）
    assert_eq!(result["roots"].as_array().unwrap().len(), 1);
    // 总节点数 = 3（root + child + grandchild）
    assert_eq!(result["count"].as_u64().unwrap(), 3);
}

#[test]
fn copy_empty_array_fails() {
    let (mut s, _root_id) = blank_session();
    let result = run(&mut s, "edit.copy", json!({"topic": []}));
    assert!(result.is_err());
}

#[test]
fn copy_invalid_id_fails_preserves_clipboard() {
    let (mut s, root_id) = blank_session();
    // 先成功复制一次
    ok(&mut s, "edit.copy", json!({"topic": [root_id]}));
    assert!(s.has_copied_topics());

    assert!(run(&mut s, "edit.copy", json!({"topic":[root_id,root_id]})).is_err());
    // 非法 ID 失败，剪贴板保留
    let result = run(&mut s, "edit.copy", json!({"topic": ["nonexistent"]}));
    assert!(result.is_err());
    assert!(s.has_copied_topics());
}
