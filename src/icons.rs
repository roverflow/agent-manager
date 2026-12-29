//! The app's own icons, drawn on a 16 point grid in the colour of the text beside them.

use rune::Icon;

macro_rules! stroke {
    ($name:ident, $body:literal) => {
        pub(crate) static $name: Icon = Icon {
            name: stringify!($name),
            view: 16.0,
            body: concat!(
                "<g fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.5\" \
                 stroke-linecap=\"round\" stroke-linejoin=\"round\">",
                $body,
                "</g>"
            ),
        };
    };
}

/// The brand mark: an "A" whose crossbar is a node.
pub(crate) static MARK: Icon = Icon {
    name: "mark",
    view: 24.0,
    body: "<path fill=\"currentColor\" d=\"M9.75 3h4.5L22 21h-4.3L12 7.76 6.3 21H2z\"/>\
           <circle fill=\"currentColor\" cx=\"12\" cy=\"18.75\" r=\"2.25\"/>",
};

stroke!(
    TRASH,
    "<path d=\"M2.8 4.4h10.4M6.2 4.4V2.8h3.6v1.6M4.2 4.4l.6 8.8h6.4l.6-8.8\"/>"
);
stroke!(
    BACK,
    "<path d=\"M5.6 3.2 2.8 6l2.8 2.8M2.8 6h6.6a3.4 3.4 0 0 1 0 6.8H6\"/>"
);
stroke!(PLUS, "<path d=\"M8 3.2v9.6M3.2 8h9.6\"/>");
stroke!(MINUS, "<path d=\"M3.2 8h9.6\"/>");
stroke!(
    SKILLS,
    "<path d=\"M2.5 4.2 8 1.8l5.5 2.4L8 6.6z\"/><path d=\"M2.5 8 8 10.4 13.5 8M2.5 11.7 8 14.1l5.5-2.4\"/>"
);
stroke!(
    PROMPT,
    "<path d=\"M3 3.5h10M3 6.5h10M3 9.5h6.5M3 12.5h4\"/>"
);
stroke!(FOLDER, "<path d=\"M1.8 12.3V3.7h4.3l1.5 1.7h6.6v6.9z\"/>");
stroke!(
    SYNC,
    "<path d=\"M13 6.5A5.3 5.3 0 0 0 3.4 5M3 9.5A5.3 5.3 0 0 0 12.6 11\"/><path d=\"M3.2 2.4V5h2.6M12.8 13.6V11h-2.6\"/>"
);
stroke!(
    GEAR,
    "<circle cx=\"8\" cy=\"8\" r=\"2\"/><path d=\"M6.89 3.38L7.02 1.83L8.98 1.83L9.11 3.38L10.48 3.95L11.67 2.94L13.06 4.33L12.05 5.52L12.62 6.89L14.17 7.02L14.17 8.98L12.62 9.11L12.05 10.48L13.06 11.67L11.67 13.06L10.48 12.05L9.11 12.62L8.98 14.17L7.02 14.17L6.89 12.62L5.52 12.05L4.33 13.06L2.94 11.67L3.95 10.48L3.38 9.11L1.83 8.98L1.83 7.02L3.38 6.89L3.95 5.52L2.94 4.33L4.33 2.94L5.52 3.95z\"/>"
);
stroke!(
    CHECK,
    "<path d=\"M3 8.5l3.2 3.2L13 4.6\" stroke-width=\"2.2\"/>"
);
stroke!(
    SEARCH,
    "<circle cx=\"7\" cy=\"7\" r=\"4.3\"/><path d=\"M10.3 10.3 13.6 13.6\"/>"
);
stroke!(CLOSE, "<path d=\"M4.2 4.2l7.6 7.6M11.8 4.2l-7.6 7.6\"/>");
stroke!(
    OPEN,
    "<path d=\"M9.2 2.8h4v4M13 3 7.6 8.4M11.4 9.4v3.8H2.8V4.6h3.8\"/>"
);
stroke!(CHEVRON, "<path d=\"M5.5 6.75 8 9.25l2.5-2.5\"/>");
stroke!(ARROW_UP, "<path d=\"M8 12.6V3.6M4.4 7.2 8 3.6l3.6 3.6\"/>");
stroke!(ARROW_DOWN, "<path d=\"M8 3.4v9M4.4 8.8 8 12.4l3.6-3.6\"/>");
stroke!(
    ARROW_LEFT,
    "<path d=\"M12.4 8H3.6M7.2 4.4 3.6 8l3.6 3.6\"/>"
);
stroke!(
    ALERT,
    "<path d=\"M8 2.4 14 13.2H2zM8 6.4v3.1\"/><circle cx=\"8\" cy=\"11.3\" r=\"0.55\" fill=\"currentColor\" stroke=\"none\"/>"
);
stroke!(
    INFO,
    "<circle cx=\"8\" cy=\"8\" r=\"5.6\"/><path d=\"M8 7.5v3.2\"/><circle cx=\"8\" cy=\"5.3\" r=\"0.6\" fill=\"currentColor\" stroke=\"none\"/>"
);
