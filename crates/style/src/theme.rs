//! 本软件自己的默认外观，文件没有带 theme 时使用。配色和取值是原创的。

use serde_json::{Value, json};

pub fn builtin() -> Value {
    json!({
        "map": { "properties": {
            "svg:fill": "#FBFBFA",
            "multi-line-colors": "#3B6FD4 #2F9E7A #D9822B #B0549E #C9483F #5B6BBF",
        }},
        "centralTopic": { "properties": {
            "shape-class": "org.xmind.topicShape.roundedRect",
            "svg:fill": "#1F2A44",
            "fo:color": "#FFFFFF",
            "fo:font-size": "22",
            "fo:font-weight": "600",
            "border-line-width": "0",
            "line-color": "#1F2A44",
            "line-width": "1.5",
            "line-class": "org.xmind.branchConnection.curve",
        }},
        "mainTopic": { "properties": {
            "shape-class": "org.xmind.topicShape.roundedRect",
            "svg:fill": "#FFFFFF",
            "fo:color": "#1F2A44",
            "fo:font-size": "16",
            "border-line-color": "inherited",
            "border-line-width": "inherited",
            "line-width": "1.5",
            "line-class": "org.xmind.branchConnection.curve",
        }},
        "subTopic": { "properties": {
            "shape-class": "org.xmind.topicShape.underline",
            "svg:fill": "none",
            "fo:color": "#1F2A44",
            "fo:font-size": "14",
            "border-line-color": "inherited",
            "border-line-width": "inherited",
            "line-class": "org.xmind.branchConnection.curve",
        }},
        "floatingTopic": { "properties": {
            "svg:fill": "#EEF1F6",
            "fo:color": "#1F2A44",
            "fo:font-size": "14",
            "border-line-width": "0",
            "line-color": "#1F2A44",
            "line-width": "1.5",
        }},
        "summaryTopic": { "properties": {
            "svg:fill": "#FFFFFF",
            "fo:color": "#1F2A44",
            "fo:font-size": "14",
            "border-line-color": "#1F2A44",
            "line-color": "#1F2A44",
        }},
        "calloutTopic": { "properties": {
            "svg:fill": "#1F2A44",
            "fo:color": "#FFFFFF",
            "fo:font-size": "13",
            "border-line-width": "0",
        }},
    })
}
