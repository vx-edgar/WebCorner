//! Window-relative rectangles for the panel's parts.
use crate::session::Edge;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    /// Half-open: left/top edges are inside, right/bottom are not.
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x as f64 && x < (self.x + self.w) as f64 && y >= self.y as f64 && y < (self.y + self.h) as f64
    }
}

pub const STRIP_W: i32 = 56;
pub const TABBAR_H: i32 = 36;

pub struct Layout {
    pub strip: Rect,
    pub tabbar: Rect,
    pub content: Rect,
}

/// Pad strip on the side facing the screen edge, tab bar across the rest, content below.
pub fn layout(edge: Edge, w: i32, h: i32) -> Layout {
    let rest_w = (w - STRIP_W).max(0);
    let (strip_x, rest_x) = match edge {
        Edge::Right => (rest_w, 0),
        Edge::Left => (0, STRIP_W),
    };
    Layout {
        strip: Rect { x: strip_x, y: 0, w: STRIP_W, h },
        tabbar: Rect { x: rest_x, y: 0, w: rest_w, h: TABBAR_H },
        content: Rect { x: rest_x, y: TABBAR_H, w: rest_w, h: (h - TABBAR_H).max(0) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_contains_is_half_open() {
        let r = Rect { x: 10, y: 10, w: 10, h: 10 };
        assert!(r.contains(10.0, 10.0));
        assert!(r.contains(19.9, 19.9));
        assert!(!r.contains(20.0, 15.0));
        assert!(!r.contains(9.9, 15.0));
    }

    #[test]
    fn layout_puts_strip_on_edge_side() {
        let l = layout(Edge::Right, 480, 1000);
        assert_eq!(l.strip, Rect { x: 424, y: 0, w: 56, h: 1000 });
        assert_eq!(l.tabbar, Rect { x: 0, y: 0, w: 424, h: 36 });
        assert_eq!(l.content, Rect { x: 0, y: 36, w: 424, h: 964 });
        let l = layout(Edge::Left, 480, 1000);
        assert_eq!(l.strip.x, 0);
        assert_eq!(l.content.x, 56);
        assert_eq!(l.tabbar, Rect { x: 56, y: 0, w: 424, h: 36 });
    }
}
