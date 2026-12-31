//! 定義の JSON を、誤りを集めながら読む。最初の誤りで止めない（spec 4.1、spec 4.20）。
//!
//! 誤りがあったところは仮の値で読み進める。誤りが一つでもあれば、読んだ結果は使わない。

use crate::error::{Issue, IssueKind};
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct Issues(RefCell<Vec<Issue>>);

impl Issues {
    pub(crate) fn add(&self, path: &str, kind: IssueKind) {
        let issue = Issue {
            path: path.to_owned(),
            kind,
        };
        // 同じ項目を二度読むことがあるため、重ねて加えない
        let mut all = self.0.borrow_mut();
        if !all.contains(&issue) {
            all.push(issue);
        }
    }

    pub(crate) fn into_vec(self) -> Vec<Issue> {
        self.0.into_inner()
    }
}

/// JSON の中の一か所。値がないとき（必須の項目の欠落）は `value` が空になる。
pub(crate) struct Node<'a> {
    value: Option<&'a Value>,
    path: String,
    issues: &'a Issues,
}

impl<'a> Node<'a> {
    pub(crate) fn new(value: &'a Value, path: &str, issues: &'a Issues) -> Self {
        Self {
            value: Some(value),
            path: path.to_owned(),
            issues,
        }
    }

    pub(crate) fn issue(&self, kind: IssueKind) {
        self.issues.add(&self.path, kind);
    }

    /// 型を確かめて取り出す。欠落はすでに報告してあるため、ここでは報告しない。
    fn get<T>(&self, expected: &'static str, f: impl Fn(&'a Value) -> Option<T>) -> Option<T> {
        let value = self.value?;
        let got = f(value);
        if got.is_none() {
            self.issue(IssueKind::WrongType { expected });
        }
        got
    }

    pub(crate) fn is_object(&self) -> bool {
        self.value.is_some_and(Value::is_object)
    }

    pub(crate) fn is_list(&self) -> bool {
        self.value.is_some_and(Value::is_array)
    }

    /// 決まった文字列か。違っていても誤りにしない。
    pub(crate) fn is(&self, text: &str) -> bool {
        self.value.is_some_and(|v| v == text)
    }

    /// 項目 `name` の一覧にある `id` を、誤りを報告せずに集める。参照の検査に使う。
    pub(crate) fn ids(&self, name: &str) -> Vec<String> {
        let list = self.value.and_then(|v| v.get(name)?.as_array());
        list.into_iter()
            .flatten()
            .filter_map(|v| Some(v.get("id")?.as_str()?.to_owned()))
            .collect()
    }

    pub(crate) fn int(&self, (min, max): (i64, i64)) -> i64 {
        let Some(value) = self.get("integer", Value::as_i64) else {
            return 0;
        };
        if !(min..=max).contains(&value) {
            self.issue(IssueKind::OutOfRange { value, min, max });
        }
        value
    }

    pub(crate) fn bool(&self) -> bool {
        self.get("boolean", Value::as_bool).unwrap_or_default()
    }

    pub(crate) fn string(&self) -> String {
        self.get("string", Value::as_str)
            .unwrap_or_default()
            .to_owned()
    }

    /// 決まった選択肢から一つ。
    pub(crate) fn choice(&self, choices: &[&'static str]) -> &'static str {
        let Some(value) = self.get("string", Value::as_str) else {
            return "";
        };
        choices.iter().find(|c| **c == value).unwrap_or_else(|| {
            self.issue(IssueKind::InvalidChoice {
                value: value.to_owned(),
                choices: choices.to_vec(),
            });
            &""
        })
    }

    /// 定義の中のほかの場所で決めた ID。
    pub(crate) fn one_of(&self, known: &[String]) -> String {
        let value = self.string();
        if self.value.is_some_and(Value::is_string) && !known.contains(&value) {
            self.issue(IssueKind::UnknownReference {
                value: value.clone(),
            });
        }
        value
    }

    pub(crate) fn list(&self) -> Vec<Node<'a>> {
        self.get("array", Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(i, v)| Node::new(v, &format!("{}[{i}]", self.path), self.issues))
            .collect()
    }

    pub(crate) fn strings(&self) -> Vec<String> {
        self.list().iter().map(Node::string).collect()
    }

    fn map(&self) -> Option<&'a Map<String, Value>> {
        self.get("object", Value::as_object)
    }

    pub(crate) fn keys(&self) -> Vec<String> {
        self.map()
            .into_iter()
            .flat_map(Map::keys)
            .cloned()
            .collect()
    }

    /// 名前が自由なオブジェクトの、すべての項目。
    pub(crate) fn entries<T>(&self, mut read: impl FnMut(&Node<'a>) -> T) -> BTreeMap<String, T> {
        self.map()
            .into_iter()
            .flatten()
            .map(|(k, v)| {
                let node = Node::new(v, &format!("{}.{k}", self.path), self.issues);
                (k.clone(), read(&node))
            })
            .collect()
    }

    /// 項目の名前が、すべて決められた ID であることを確かめる。
    pub(crate) fn check_keys(&self, known: &[String]) {
        for key in self.keys().into_iter().filter(|k| !known.contains(k)) {
            self.issues.add(
                &format!("{}.{key}", self.path),
                IssueKind::UnknownReference { value: key },
            );
        }
    }

    pub(crate) fn object(&self) -> Object<'a> {
        Object {
            map: self.map(),
            path: self.path.clone(),
            issues: self.issues,
            read: RefCell::default(),
        }
    }
}

/// 項目の名前が決まっているオブジェクト。
pub(crate) struct Object<'a> {
    map: Option<&'a Map<String, Value>>,
    path: String,
    issues: &'a Issues,
    read: RefCell<Vec<&'static str>>,
}

impl<'a> Object<'a> {
    /// 省略できる項目。
    pub(crate) fn opt(&self, name: &'static str) -> Option<Node<'a>> {
        self.read.borrow_mut().push(name);
        let value = self.map?.get(name)?;
        Some(Node::new(
            value,
            &format!("{}.{name}", self.path),
            self.issues,
        ))
    }

    /// 必須の項目。
    pub(crate) fn req(&self, name: &'static str) -> Node<'a> {
        self.opt(name).unwrap_or_else(|| {
            let path = format!("{}.{name}", self.path);
            if self.map.is_some() {
                self.issues.add(&path, IssueKind::Missing);
            }
            Node {
                value: None,
                path,
                issues: self.issues,
            }
        })
    }

    /// 読んでいない項目が残っていれば、書き間違いとして報告する。
    pub(crate) fn no_other_fields(&self) {
        let read = self.read.borrow();
        for key in self.map.into_iter().flat_map(Map::keys) {
            if !read.contains(&key.as_str()) {
                self.issues
                    .add(&format!("{}.{key}", self.path), IssueKind::UnknownField);
            }
        }
    }
}
