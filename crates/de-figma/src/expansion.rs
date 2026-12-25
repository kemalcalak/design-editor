//! How far instances inside instances are expanded.

/// How often a component may sit inside instances of itself. An instance can
/// hold others of its own component through swaps; only a broken file nests
/// one endlessly.
const MAX_SELF_NESTING: usize = 8;

/// How many instances inside an instance of their own component are expanded
/// for one instance on the page. With several of them in the component the
/// nesting limit alone lets their number grow with every level.
const MAX_REPEATS: usize = 1000;

/// The components being expanded, outermost first.
#[derive(Debug, Default)]
pub struct Expansion {
    open: Vec<String>,
    repeats: usize,
}

impl Expansion {
    /// Whether another instance of `component` here is to stay unexpanded.
    pub(crate) fn is_endless(&self, component: &str) -> bool {
        let nested = self.open.iter().filter(|open| *open == component).count();
        nested >= MAX_SELF_NESTING || (nested > 0 && self.repeats >= MAX_REPEATS)
    }

    pub(crate) fn enter(&mut self, component: String) {
        self.repeats += usize::from(self.open.contains(&component));
        self.open.push(component);
    }

    pub(crate) fn leave(&mut self) {
        self.open.pop();
        if self.open.is_empty() {
            self.repeats = 0;
        }
    }
}
