use kashkol_core::mcp::McpServer;
use kashkol_core::{Error, Suggestions};
use kashkol_library::{DetailsChange, Library};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn library(name: &str) -> (Temp, Library, i64) {
    let dir = std::env::temp_dir().join(format!("kashkol-core-{name}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let library = Library::create(dir.join("Books")).unwrap();
    let source = dir.join("Gulistan - Saadi.fb2");
    fs::write(&source, "text").unwrap();
    let id = library.add(source).unwrap().book_id;
    (Temp(dir), library, id)
}

fn call(server: &McpServer, tool: &str, args: Value) -> (Value, bool) {
    let line = json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": tool, "arguments": args}});
    let answer: Value = serde_json::from_str(&server.handle(&line.to_string()).unwrap()).unwrap();
    assert_eq!(answer["id"], 7);
    let text = answer["result"]["content"][0]["text"].as_str().unwrap();
    let failed = answer["result"]["isError"].as_bool().unwrap();
    (
        serde_json::from_str(text).unwrap_or_else(|_| text.into()),
        failed,
    )
}

#[test]
fn agents_only_suggest() {
    let (_temp, library, id) = library("suggest");
    let server = McpServer::new(library.clone());
    let (found, _) = call(&server, "search_books", json!({"query": "author:saadi"}));
    assert_eq!(
        (&found["total"], &found["books"][0]["book_id"]),
        (&json!(1), &json!(id))
    );

    let change = json!({"book_id": id, "reason": "Urdu title", "changes": {"title": "گلستان", "tags": ["Poetry"]}});
    let (answer, failed) = call(&server, "suggest_changes", change);
    assert!(!failed, "{answer}");
    assert_eq!(library.book(id).unwrap().title, "Gulistan");
    let (waiting, _) = call(&server, "list_suggestions", json!({}));
    assert_eq!(waiting["suggestions"][0]["book_title"], "Gulistan");

    let suggestions = Suggestions::new(library.clone());
    let list = suggestions.list().unwrap();
    assert_eq!(list.len(), 1);
    let book = suggestions.accept(&list[0].id).unwrap();
    assert_eq!(
        (book.title.as_str(), book.tags),
        ("گلستان", vec!["Poetry".to_string()])
    );
    assert!(suggestions.list().unwrap().is_empty());
    assert!(matches!(
        suggestions.accept(&list[0].id),
        Err(Error::SuggestionNotFound)
    ));
}

#[test]
fn rejecting_and_bad_suggestions() {
    let (_temp, library, id) = library("reject");
    let server = McpServer::new(library.clone());
    for bad in [
        json!({"book_id": id, "reason": "x", "changes": {}}),
        json!({"book_id": id, "reason": "x", "changes": {"cover": "x"}}),
        json!({"book_id": id, "reason": "x", "changes": {"tags": "not a list"}}),
        json!({"book_id": id + 1, "reason": "x", "changes": {"title": "a"}}),
        json!({"book_id": id, "changes": {"title": "a"}}),
    ] {
        assert!(call(&server, "suggest_changes", bad.clone()).1, "{bad}");
    }
    let suggestions = Suggestions::new(library.clone());
    assert!(suggestions.list().unwrap().is_empty());
    let update = DetailsChange {
        title: Some("New".into()),
        ..DetailsChange::default()
    };
    let added = suggestions.add(id, update, "why".into()).unwrap();
    suggestions.reject(&added.id).unwrap();
    assert_eq!(library.book(id).unwrap().title, "Gulistan");
    for id in ["../library", "", "a/b"] {
        assert!(matches!(
            suggestions.reject(id),
            Err(Error::SuggestionNotFound)
        ));
    }
}

#[test]
fn protocol() {
    let (_temp, library, _) = library("protocol");
    let server = McpServer::new(library);
    let ask = |v: Value| -> Value {
        serde_json::from_str(&server.handle(&v.to_string()).unwrap()).unwrap()
    };
    let init = ask(
        json!({"jsonrpc": "2.0", "id": "a", "method": "initialize", "params": {"protocolVersion": "2024-11-05"}}),
    );
    assert_eq!(init["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(init["id"], "a");
    let tools = ask(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}));
    assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 8);
    assert_eq!(
        ask(json!({"jsonrpc": "2.0", "id": 1, "method": "x"}))["error"]["code"],
        -32601
    );
    assert!(server
        .handle(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
        .is_none());
    assert!(server.handle("{nonsense").unwrap().contains("-32700"));
    assert!(call(&server, "no_such_tool", json!({})).1);

    let mut out = Vec::new();
    server
        .run(
            "\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n".as_bytes(),
            &mut out,
        )
        .unwrap();
    assert_eq!(out.iter().filter(|c| **c == b'\n').count(), 1);
}

#[test]
fn searching_inside_books() {
    let (_temp, library, id) = library("inside");
    let server = McpServer::new(library.clone());
    let query = json!({"query": "nightingale"});
    let (answer, failed) = call(&server, "search_inside_books", query.clone());
    assert!(!failed, "{answer}");
    assert_eq!(answer["books"], json!([]));
    assert!(answer["note"]
        .as_str()
        .unwrap()
        .starts_with("1 books are not indexed"));

    let job = library.books_to_index().unwrap().remove(0);
    let section = kashkol_library::TextSection {
        chapter: "Spring".into(),
        page: None,
        text: "The nightingale sings in the rose garden.".into(),
    };
    library.index_text(&job.sha256, vec![section]).unwrap();
    for args in [
        query,
        json!({"query": "rose gard", "book_id": id, "limit": 5}),
    ] {
        let (answer, failed) = call(&server, "search_inside_books", args);
        assert!(!failed, "{answer}");
        assert_eq!(answer.get("note"), None);
        let book = &answer["books"][0];
        assert_eq!(
            (&book["book_id"], &book["matching_passages"]),
            (&json!(id), &json!(1))
        );
        assert_eq!(book["passages"][0]["chapter"], "Spring");
        assert_eq!(
            book["passages"][0]["text"],
            "The nightingale sings in the rose garden."
        );
    }
    let (_, failed) = call(&server, "search_inside_books", json!({}));
    assert!(failed);
}

#[test]
fn agents_and_hardcover() {
    let (_temp, library, id) = library("hardcover");
    let plain = McpServer::new(library.clone());
    let names = |server: &McpServer| {
        let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}).to_string();
        server.handle(&line).unwrap().contains("hardcover")
    };
    // This build has no client id: there is nothing of it
    assert!(!names(&plain));
    assert!(call(&plain, "hardcover_status", json!({})).1);

    let server = McpServer::new(library.clone()).with_hardcover();
    assert!(names(&server));
    let suggestion = json!({"book_id": id, "hardcover_book_id": 31, "reason": "Same poet"});
    for tool in ["hardcover_status", "suggest_hardcover_book"] {
        let args = if tool == "hardcover_status" {
            json!({})
        } else {
            suggestion.clone()
        };
        let (answer, failed) = call(&server, tool, args);
        assert!(!failed);
        assert_eq!(
            answer,
            json!({"status": "Hardcover is switched off in Kashkol."})
        );
    }
    assert!(Suggestions::new(library.clone()).list().unwrap().is_empty());

    library.set_hardcover(true).unwrap();
    let (status, _) = call(&server, "hardcover_status", json!({}));
    assert_eq!(status["signed_in"], false);
    assert!(!call(&server, "suggest_hardcover_book", suggestion).1);
    assert_eq!(library.hardcover_link(id).unwrap(), None);

    let suggestions = Suggestions::new(library.clone());
    let list = suggestions.list().unwrap();
    suggestions.accept(&list[0].id).unwrap();
    let (book, _) = call(&server, "get_book", json!({"book_id": id}));
    assert_eq!(book["hardcover"]["url"], "https://hardcover.app/id/book/31");
    assert_eq!(library.book(id).unwrap().title, "Gulistan");
}
