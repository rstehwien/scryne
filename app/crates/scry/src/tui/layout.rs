//! Named layouts: their TOML schema and validation, the runtime copy the
//! user resizes and splits, the geometry of groups on screen with compact
//! collapse, and routing of new panels to groups.
//!
//! Parsing and validation are separate from drawing: [`Layouts::parse`]
//! checks a file, [`Live::arrange`] lays a valid layout out in a rectangle.
//! The built-in layouts are in `layouts.toml` beside this file; a
//! `layouts.toml` in the client configuration directory replaces any of them
//! by name and adds its own.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ratatui::layout::{Constraint, Layout, Rect};
use serde::{Deserialize, Serialize};

/// The built-in layouts.
pub const BUILT_IN: &str = include_str!("layouts.toml");

/// A group's smallest usable size when its node names none.
pub const MIN_WIDTH: u16 = 16;
pub const MIN_HEIGHT: u16 = 4;

/// Cells of slack a hidden area needs before it returns, so a window resized
/// near a threshold does not flicker.
const MARGIN: u16 = 2;

/// A panel's routing role: the destination key a layout routes it by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Attention,
    Projects,
    Agent,
    Document,
    Scratch,
    Terminal,
}

impl Role {
    pub const ALL: [Self; 6] =
        [Self::Attention, Self::Projects, Self::Agent, Self::Document, Self::Scratch, Self::Terminal];

    pub fn name(self) -> &'static str {
        match self {
            Self::Attention => "attention",
            Self::Projects => "projects",
            Self::Agent => "agent",
            Self::Document => "document",
            Self::Scratch => "scratch",
            Self::Terminal => "terminal",
        }
    }

    /// What a group routed this role holds, in a sentence.
    pub fn plural(self) -> &'static str {
        match self {
            Self::Attention => "attention",
            Self::Projects => "projects",
            Self::Agent => "agents",
            Self::Document => "documents",
            Self::Scratch => "scratches",
            Self::Terminal => "terminals",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|role| role.name() == name)
    }
}

/// How a node arranges its children, or a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Row,
    Column,
    Group,
}

/// One layout node: a row or column of children, or a group of tabs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// A named area: a region that can be collapsed as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<String>,
    /// Relative shares of the children; equal when omitted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weights: Vec<u16>,
    /// Preferred cells along the parent's direction, instead of a weight.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_width: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_height: Option<u16>,
    /// When space runs short, areas with a priority hide, lowest first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collapse: Option<u8>,
}

impl Node {
    fn group(label: String) -> Self {
        Self {
            kind: Kind::Group,
            label: Some(label),
            area: None,
            children: Vec::new(),
            weights: Vec::new(),
            size: None,
            min_width: None,
            min_height: None,
            collapse: None,
        }
    }

    fn weight(&self, index: usize) -> u16 {
        self.weights.get(index).copied().unwrap_or(1)
    }
}

/// A routing rule: the first rule matching a new panel picks its group.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// The panel's role.
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// The workspace connection's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    /// The project's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// The session's launch profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    pub group: String,
}

impl Rule {
    fn conditions(&self) -> [&Option<String>; 4] {
        [&self.role, &self.workspace, &self.project, &self.profile]
    }

    fn matches(&self, request: &Request<'_>) -> bool {
        let values = [Some(request.role.name()), request.workspace, request.project, request.profile];
        self.conditions().iter().zip(values).all(|(condition, value)| match condition {
            Some(wanted) => value == Some(wanted.as_str()),
            None => true,
        })
    }

    /// This rule matches everything `later` would.
    fn covers(&self, later: &Rule) -> bool {
        self.conditions().iter().zip(later.conditions()).all(|(mine, theirs)| mine.is_none() || *mine == theirs)
    }
}

/// One named layout as configured.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub label: String,
    pub root: String,
    pub fallback_group: String,
    pub nodes: BTreeMap<String, Node>,
    /// Role name to group.
    #[serde(default)]
    pub destinations: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<Rule>,
}

impl Definition {
    fn is_group(&self, id: &str) -> bool {
        self.nodes.get(id).is_some_and(|node| node.kind == Kind::Group)
    }

    /// Checks references, the tree, weights and destinations; returns
    /// warnings, such as rules an earlier rule shadows.
    pub fn validate(&self) -> Result<Vec<String>, String> {
        if !self.nodes.contains_key(&self.root) {
            return Err(format!("root {:?} is not a node", self.root));
        }
        let mut parents: BTreeMap<&str, &str> = BTreeMap::new();
        for (id, node) in &self.nodes {
            match node.kind {
                Kind::Group if !node.children.is_empty() => return Err(format!("group {id:?} has children")),
                Kind::Group => {}
                Kind::Row | Kind::Column => {
                    if node.children.is_empty() {
                        return Err(format!("{id:?} has no children"));
                    }
                    if !node.weights.is_empty() && node.weights.len() != node.children.len() {
                        return Err(format!(
                            "{id:?} has {} weights for {} children",
                            node.weights.len(),
                            node.children.len()
                        ));
                    }
                    if node.weights.contains(&0) {
                        return Err(format!("{id:?} has a weight that is not positive"));
                    }
                }
            }
            if node.size == Some(0) {
                return Err(format!("{id:?} has size 0"));
            }
            for child in &node.children {
                if !self.nodes.contains_key(child) {
                    return Err(format!("{id:?} names child {child:?}, which is not a node"));
                }
                if *child == self.root {
                    return Err(format!("the root {child:?} is a child of {id:?}"));
                }
                if let Some(other) = parents.insert(child, id) {
                    return Err(format!("{child:?} has two parents, {other:?} and {id:?}"));
                }
            }
        }
        // Each node but the root has one parent, so a cycle is unreachable.
        let mut seen = BTreeSet::new();
        let mut stack = vec![self.root.as_str()];
        while let Some(id) = stack.pop() {
            seen.insert(id);
            stack.extend(self.nodes[id].children.iter().map(String::as_str));
        }
        if let Some(id) = self.nodes.keys().find(|id| !seen.contains(id.as_str())) {
            return Err(format!("{id:?} is not reachable from the root {:?}", self.root));
        }
        let group = |id: &str, what: &str| {
            if self.is_group(id) { Ok(()) } else { Err(format!("{what} {id:?} is not a group")) }
        };
        group(&self.fallback_group, "fallback_group")?;
        for (role, id) in &self.destinations {
            if Role::parse(role).is_none() {
                return Err(format!("destination {role:?} is not a panel type"));
            }
            group(id, &format!("destination {role}"))?;
        }
        let mut warnings = Vec::new();
        for (index, rule) in self.rules.iter().enumerate() {
            group(&rule.group, &format!("rule {}'s group", index + 1))?;
            if let Some(role) = &rule.role
                && Role::parse(role).is_none()
            {
                return Err(format!("rule {}'s type {role:?} is not a panel type", index + 1));
            }
            if let Some(earlier) = self.rules[..index].iter().position(|earlier| earlier.covers(rule)) {
                warnings.push(format!("rule {} is shadowed by rule {}", index + 1, earlier + 1));
            }
        }
        Ok(warnings)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u32,
    default_layout: Option<String>,
    focus_mode: Option<bool>,
    restore_layout: Option<bool>,
    remember_panel_placement: Option<bool>,
    #[serde(default)]
    layouts: BTreeMap<String, Definition>,
}

/// Every named layout and the settings that go with them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layouts {
    pub default_layout: String,
    /// Focus mode at first start.
    pub focus_mode: bool,
    /// Restore the open panels at start.
    pub restore_layout: bool,
    /// Remember where the user moves panels.
    pub remember_placement: bool,
    pub layouts: BTreeMap<String, Definition>,
}

impl Layouts {
    pub fn built_in() -> Self {
        Self::parse(BUILT_IN, None).expect("the built-in layouts are valid").0
    }

    pub fn path(config: &Path) -> PathBuf {
        config.join("layouts.toml")
    }

    /// Parses a layouts file over `base`, whose layouts and settings it
    /// replaces where it names them; returns warnings beside.
    pub fn parse(text: &str, base: Option<&Self>) -> Result<(Self, Vec<String>), String> {
        let file: File = toml::from_str(text).map_err(|error| error.to_string())?;
        if file.version != 1 {
            return Err(format!("version {} is not 1", file.version));
        }
        let mut warnings = Vec::new();
        for (name, definition) in &file.layouts {
            let found = definition.validate().map_err(|error| format!("layout {name:?}: {error}"))?;
            warnings.extend(found.into_iter().map(|warning| format!("layout {name:?}: {warning}")));
        }
        let mut layouts = base.map(|base| base.layouts.clone()).unwrap_or_default();
        layouts.extend(file.layouts);
        let default_layout = file
            .default_layout
            .or_else(|| base.map(|base| base.default_layout.clone()))
            .ok_or("default_layout is missing")?;
        if !layouts.contains_key(&default_layout) {
            return Err(format!("default_layout {default_layout:?} is not a layout"));
        }
        let get = |value: Option<bool>, read: fn(&Self) -> bool| value.or_else(|| base.map(read)).unwrap_or(true);
        Ok((
            Self {
                default_layout,
                focus_mode: get(file.focus_mode, |b| b.focus_mode),
                restore_layout: get(file.restore_layout, |b| b.restore_layout),
                remember_placement: get(file.remember_panel_placement, |b| b.remember_placement),
                layouts,
            },
            warnings,
        ))
    }

    /// The built-in layouts with the user's file over them. A file that does
    /// not parse or validate leaves the built-in layouts, with a notice.
    pub fn load(config: &Path) -> (Self, Option<String>) {
        let built_in = Self::built_in();
        let path = Self::path(config);
        match std::fs::read_to_string(&path) {
            Ok(text) => match Self::parse(&text, Some(&built_in)) {
                Ok((layouts, warnings)) if warnings.is_empty() => (layouts, None),
                Ok((layouts, warnings)) => (layouts, Some(format!("{}: {}", path.display(), warnings.join("; ")))),
                Err(error) => (built_in, Some(format!("{} ignored: {error}", path.display()))),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (built_in, None),
            Err(error) => (built_in, Some(format!("{} ignored: {error}", path.display()))),
        }
    }

    /// Layout names, the default first.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.layouts.keys().cloned().collect();
        names.sort_by_key(|name| *name != self.default_layout);
        names
    }
}

/// A boundary between two shown siblings, which a drag or Resize split moves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Divider {
    pub node: String,
    /// The children on either side, as indices into the node's children.
    pub first: usize,
    pub second: usize,
    /// In a row: the boundary is a vertical line.
    pub row: bool,
    /// The one-cell line between the two children, across the node.
    pub rect: Rect,
    /// Where the first child starts, and both children's lengths.
    pub start: u16,
    pub first_len: u16,
    pub second_len: u16,
}

/// Groups laid out on screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Arranged {
    pub groups: Vec<(String, Rect)>,
    pub dividers: Vec<Divider>,
    /// Areas hidden for space, by label.
    pub auto_hidden: Vec<String>,
    /// Only the focused group is shown.
    pub maximized: bool,
}

impl Arranged {
    pub fn rect(&self, group: &str) -> Option<Rect> {
        self.groups.iter().find(|(id, _)| id == group).map(|(_, rect)| *rect)
    }
}

/// What a new panel is routed by.
#[derive(Clone, Copy, Debug)]
pub struct Request<'a> {
    pub role: Role,
    pub workspace: Option<&'a str>,
    pub project: Option<&'a str>,
    pub profile: Option<&'a str>,
}

/// The active layout as the user has adjusted it: sizes, splits, hidden
/// areas and destination changes. Switching layouts starts a new one from
/// the definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Live {
    pub name: String,
    pub def: Definition,
    /// Areas the user collapsed; they stay collapsed until shown again.
    pub hidden: BTreeSet<String>,
    /// The last group split number used.
    pub splits: u32,
}

impl Live {
    pub fn new(name: &str, def: Definition) -> Self {
        Self { name: name.to_string(), def, hidden: BTreeSet::new(), splits: 0 }
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.def.nodes.get(id)
    }

    pub fn is_group(&self, id: &str) -> bool {
        self.def.is_group(id)
    }

    /// Groups in layout order.
    pub fn groups(&self) -> Vec<String> {
        let mut groups = Vec::new();
        self.walk(&self.def.root, &mut |id, node| {
            if node.kind == Kind::Group {
                groups.push(id.to_string());
            }
        });
        groups
    }

    fn walk(&self, id: &str, visit: &mut impl FnMut(&str, &Node)) {
        let Some(node) = self.def.nodes.get(id) else { return };
        visit(id, node);
        for child in &node.children {
            self.walk(child, visit);
        }
    }

    /// A node's label: its own, its area's, or its ID.
    pub fn label(&self, id: &str) -> String {
        self.node(id)
            .and_then(|node| node.label.clone().or_else(|| node.area.clone()))
            .unwrap_or_else(|| id.to_string())
    }

    /// The parent of a node and its index there.
    pub fn parent(&self, id: &str) -> Option<(String, usize)> {
        self.def.nodes.iter().find_map(|(parent, node)| {
            node.children.iter().position(|child| child == id).map(|index| (parent.clone(), index))
        })
    }

    /// `group` is `node` or inside it.
    pub fn contains(&self, node: &str, group: &str) -> bool {
        let mut current = Some(group.to_string());
        while let Some(id) = current {
            if id == node {
                return true;
            }
            current = self.parent(&id).map(|(parent, _)| parent);
        }
        false
    }

    /// Area nodes and their labels, in layout order.
    pub fn areas(&self) -> Vec<(String, String)> {
        let mut areas = Vec::new();
        self.walk(&self.def.root, &mut |id, node| {
            if let Some(area) = &node.area {
                areas.push((id.to_string(), area.clone()));
            }
        });
        areas
    }

    /// The area node a group sits in, if any.
    pub fn area_of(&self, group: &str) -> Option<String> {
        self.areas().into_iter().map(|(id, _)| id).find(|id| self.contains(id, group))
    }

    /// The roles routed to a group by default.
    pub fn roles_of(&self, group: &str) -> Vec<Role> {
        Role::ALL
            .into_iter()
            .filter(|role| self.def.destinations.get(role.name()).is_some_and(|target| target == group))
            .collect()
    }

    /// A node's smallest usable size: a group's own, or what its children
    /// need side by side or stacked.
    fn min_size(&self, id: &str) -> (u16, u16) {
        let Some(node) = self.node(id) else { return (MIN_WIDTH, MIN_HEIGHT) };
        let (width, height) = match node.kind {
            Kind::Group => (MIN_WIDTH, MIN_HEIGHT),
            Kind::Row | Kind::Column => {
                let sizes: Vec<(u16, u16)> = node.children.iter().map(|child| self.min_size(child)).collect();
                // One divider cell between each two children.
                let gaps = u16::try_from(sizes.len().saturating_sub(1)).unwrap_or(u16::MAX);
                let sum = |pick: fn(&(u16, u16)) -> u16| sizes.iter().map(pick).fold(gaps, u16::saturating_add);
                let max = |pick: fn(&(u16, u16)) -> u16| sizes.iter().map(pick).max().unwrap_or(0);
                if node.kind == Kind::Row { (sum(|s| s.0), max(|s| s.1)) } else { (max(|s| s.0), sum(|s| s.1)) }
            }
        };
        (node.min_width.unwrap_or(width), node.min_height.unwrap_or(height))
    }

    fn shown(&self, id: &str, hidden: &BTreeSet<String>) -> bool {
        if hidden.contains(id) {
            return false;
        }
        let Some(node) = self.node(id) else { return false };
        node.kind == Kind::Group || node.children.iter().any(|child| self.shown(child, hidden))
    }

    /// Lays the shown nodes out in `area`, hiding `hidden`.
    pub fn place(&self, area: Rect, hidden: &BTreeSet<String>) -> Arranged {
        let mut arranged = Arranged::default();
        if self.shown(&self.def.root, hidden) {
            self.place_node(&self.def.root, area, hidden, &mut arranged);
        }
        arranged
    }

    fn place_node(&self, id: &str, area: Rect, hidden: &BTreeSet<String>, out: &mut Arranged) {
        let node = &self.def.nodes[id];
        if node.kind == Kind::Group {
            out.groups.push((id.to_string(), area));
            return;
        }
        let visible: Vec<usize> =
            (0..node.children.len()).filter(|index| self.shown(&node.children[*index], hidden)).collect();
        let constraints = visible.iter().map(|index| match self.def.nodes[&node.children[*index]].size {
            Some(size) => Constraint::Length(size),
            None => Constraint::Fill(node.weight(*index)),
        });
        let row = node.kind == Kind::Row;
        // Children are one divider cell apart.
        let rects =
            if row { Layout::horizontal(constraints) } else { Layout::vertical(constraints) }.spacing(1).split(area);
        for (n, index) in visible.iter().enumerate() {
            self.place_node(&node.children[*index], rects[n], hidden, out);
            if let (Some(next), Some(next_rect)) = (visible.get(n + 1), rects.get(n + 1)) {
                let a = rects[n];
                let (rect, start, first_len, second_len) = if row {
                    let rect = Rect { x: a.right(), y: area.y, width: 1, height: area.height };
                    (rect, a.x, a.width, next_rect.width)
                } else {
                    let rect = Rect { x: area.x, y: a.bottom(), width: area.width, height: 1 };
                    (rect, a.y, a.height, next_rect.height)
                };
                out.dividers.push(Divider {
                    node: id.to_string(),
                    first: *index,
                    second: *next,
                    row,
                    rect,
                    start,
                    first_len,
                    second_len,
                });
            }
        }
    }

    fn fits(&self, arranged: &Arranged) -> bool {
        arranged.groups.iter().all(|(id, rect)| {
            let (width, height) = self.min_size(id);
            rect.width >= width && rect.height >= height
        })
    }

    /// Areas that hide for space, first to hide first.
    fn collapse_order(&self) -> Vec<String> {
        let mut order: Vec<(u8, String)> = self
            .def
            .nodes
            .iter()
            .filter_map(|(id, node)| node.collapse.map(|priority| (priority, id.clone())))
            .collect();
        order.sort();
        order.into_iter().map(|(_, id)| id).collect()
    }

    /// Lays the layout out in `area` for the focused group: areas the user
    /// collapsed stay hidden; when groups would be smaller than their
    /// minimum, areas hide by priority into `auto`, never one holding the
    /// focused group, and return once they fit again with a margin. When
    /// nothing more can hide, only the focused group is shown. The saved
    /// geometry is never changed.
    pub fn arrange(&self, area: Rect, focused: &str, auto: &mut BTreeSet<String>) -> Arranged {
        let protect = |id: &str| self.contains(id, focused);
        auto.retain(|id| self.def.nodes.contains_key(id) && !protect(id));
        let hidden_with = |auto: &BTreeSet<String>| -> BTreeSet<String> {
            self.hidden.iter().filter(|id| !protect(id)).chain(auto.iter()).cloned().collect()
        };
        let order = self.collapse_order();
        let roomy =
            Rect { width: area.width.saturating_sub(MARGIN), height: area.height.saturating_sub(MARGIN), ..area };
        // Areas return, last hidden first, when they fit with room to spare.
        let restore = |auto: &mut BTreeSet<String>| {
            for id in order.iter().rev() {
                if auto.contains(id) {
                    let mut trial = auto.clone();
                    trial.remove(id);
                    if self.fits(&self.place(roomy, &hidden_with(&trial))) {
                        *auto = trial;
                    }
                }
            }
        };
        restore(auto);
        loop {
            let arranged = self.place(area, &hidden_with(auto));
            if self.fits(&arranged) && !arranged.groups.is_empty() {
                // Hiding a later area may leave room for an earlier one.
                restore(auto);
                let mut arranged = self.place(area, &hidden_with(auto));
                arranged.auto_hidden = order.iter().filter(|id| auto.contains(*id)).map(|id| self.label(id)).collect();
                return arranged;
            }
            let next = order.iter().find(|id| !auto.contains(*id) && !protect(id) && !self.hidden.contains(*id));
            match next {
                Some(id) => {
                    auto.insert(id.clone());
                }
                None => {
                    return Arranged {
                        groups: vec![(focused.to_string(), area)],
                        dividers: Vec::new(),
                        auto_hidden: vec!["everything but the focused group".into()],
                        maximized: true,
                    };
                }
            }
        }
    }

    /// Moves a boundary so the first child is `first` cells long, within
    /// both children's minimums. A child with a preferred size takes the
    /// new size; between two weighted children the weights change, leaving
    /// the node's other children, shown or hidden, as they were.
    pub fn resize(&mut self, divider: &Divider, first: u16) {
        let Some(node) = self.def.nodes.get(&divider.node) else { return };
        let (Some(a), Some(b)) =
            (node.children.get(divider.first).cloned(), node.children.get(divider.second).cloned())
        else {
            return;
        };
        let along = |size: (u16, u16)| if divider.row { size.0 } else { size.1 };
        let total = divider.first_len.saturating_add(divider.second_len);
        let low = along(self.min_size(&a)).min(total);
        let high = total.saturating_sub(along(self.min_size(&b))).max(low);
        let first = first.clamp(low, high);
        if self.def.nodes[&a].size.is_some() {
            self.def.nodes.get_mut(&a).expect("a child node").size = Some(first.max(1));
            return;
        }
        if self.def.nodes[&b].size.is_some() {
            self.def.nodes.get_mut(&b).expect("a child node").size = Some((total - first).max(1));
            return;
        }
        let node = self.def.nodes.get_mut(&divider.node).expect("the divider's node");
        if node.weights.is_empty() {
            node.weights = vec![1; node.children.len()];
        }
        // Scale every weight alike until the pair can express one cell.
        let pair = u32::from(node.weights[divider.first]) + u32::from(node.weights[divider.second]);
        let wanted = u32::from(total.max(1)) * 4;
        if pair < wanted {
            let factor = wanted.div_ceil(pair.max(1));
            let biggest = node.weights.iter().copied().max().map_or(1, u32::from);
            let factor = factor.min(u32::from(u16::MAX) / biggest).max(1);
            for weight in &mut node.weights {
                // Bounded by the factor's limit above.
                *weight = u16::try_from(u32::from(*weight) * factor).unwrap_or(u16::MAX);
            }
        }
        let pair = u32::from(node.weights[divider.first]) + u32::from(node.weights[divider.second]);
        let share = (pair * u32::from(first) / u32::from(total.max(1))).clamp(1, pair.saturating_sub(1).max(1));
        // Both are at most `pair`, the sum of two u16 weights, and the first
        // share is clamped below it.
        node.weights[divider.first] = u16::try_from(share).unwrap_or(u16::MAX);
        node.weights[divider.second] = u16::try_from(pair - share).unwrap_or(u16::MAX).max(1);
    }

    /// Splits `group`: a new empty group beside it, right or below. Returns
    /// the new group's ID.
    pub fn split(&mut self, group: &str, right: bool) -> String {
        self.splits += 1;
        let id = format!("split-{}", self.splits);
        let kind = if right { Kind::Row } else { Kind::Column };
        let parent = self.parent(group);
        match &parent {
            Some((parent, index)) if self.def.nodes[parent].kind == kind => {
                let node = self.def.nodes.get_mut(parent).expect("the parent node");
                if node.weights.is_empty() {
                    node.weights = vec![1; node.children.len()];
                }
                let weight = node.weights[*index];
                node.children.insert(index + 1, id.clone());
                node.weights.insert(index + 1, weight);
            }
            _ => {
                // A box takes the group's place, size and area.
                let boxed = format!("{id}-box");
                let inner = self.def.nodes.get_mut(group).expect("the split group");
                let node = Node {
                    kind,
                    label: None,
                    area: inner.area.take(),
                    children: vec![group.to_string(), id.clone()],
                    weights: vec![1, 1],
                    size: inner.size.take(),
                    min_width: None,
                    min_height: None,
                    collapse: inner.collapse.take(),
                };
                self.def.nodes.insert(boxed.clone(), node);
                match parent {
                    Some((parent, index)) => {
                        self.def.nodes.get_mut(&parent).expect("the parent node").children[index] = boxed;
                    }
                    None => self.def.root = boxed,
                }
            }
        }
        self.def.nodes.insert(id.clone(), Node::group(format!("Split {}", self.splits)));
        id
    }

    /// Removes a group the user split off; configured groups stay. A box
    /// left with one child gives its place back to that child.
    pub fn remove_split(&mut self, group: &str) -> bool {
        if !group.starts_with("split-") || !self.is_group(group) {
            return false;
        }
        let Some((parent, index)) = self.parent(group) else { return false };
        let node = self.def.nodes.get_mut(&parent).expect("the parent node");
        node.children.remove(index);
        if !node.weights.is_empty() {
            node.weights.remove(index);
        }
        self.def.nodes.remove(group);
        self.def.destinations.retain(|_, target| target != group);
        let node = &self.def.nodes[&parent];
        if parent.ends_with("-box") && node.children.len() == 1 {
            let only = node.children[0].clone();
            let boxed = self.def.nodes.remove(&parent).expect("the box");
            let child = self.def.nodes.get_mut(&only).expect("the box's child");
            child.size = child.size.or(boxed.size);
            child.area = child.area.take().or(boxed.area);
            child.collapse = child.collapse.or(boxed.collapse);
            match self.parent(&parent) {
                Some((grandparent, index)) => {
                    self.def.nodes.get_mut(&grandparent).expect("the grandparent").children[index] = only;
                }
                None => self.def.root = only,
            }
        }
        true
    }

    /// The group for a new or reopened panel: an explicit destination, the
    /// remembered placement, the first matching rule, the role's
    /// destination, then the fallback group. A named group that no longer
    /// exists is passed over with a notice.
    pub fn route(
        &self,
        request: &Request<'_>,
        explicit: Option<&str>,
        remembered: Option<&str>,
    ) -> (String, Option<String>) {
        let rule = self.def.rules.iter().find(|rule| rule.matches(request)).map(|rule| rule.group.as_str());
        let destination = self.def.destinations.get(request.role.name()).map(String::as_str);
        let mut missing = Vec::new();
        for (what, candidate) in [
            ("destination", explicit),
            ("remembered group", remembered),
            ("rule's group", rule),
            ("default group", destination),
        ] {
            if let Some(id) = candidate {
                if self.is_group(id) {
                    return (id.to_string(), notice(&missing, id));
                }
                missing.push(format!("its {what} {id}"));
            }
        }
        let fallback = self.def.fallback_group.clone();
        let notice = notice(&missing, &fallback);
        (fallback, notice)
    }
}

fn notice(missing: &[String], chosen: &str) -> Option<String> {
    (!missing.is_empty()).then(|| format!("{} no longer exists; opened in {chosen}", missing.join(" and ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn live(name: &str) -> Live {
        let layouts = Layouts::built_in();
        Live::new(name, layouts.layouts[name].clone())
    }

    fn request(role: Role) -> Request<'static> {
        Request { role, workspace: Some("alpha"), project: Some("atlas"), profile: None }
    }

    #[test]
    fn the_three_built_in_layouts_load_and_route_by_type() {
        let layouts = Layouts::built_in();
        assert_eq!(layouts.names(), ["documents-centered", "agents-centered", "shared-work"]);
        assert!(layouts.focus_mode && layouts.restore_layout && layouts.remember_placement);
        let documents = live("documents-centered");
        assert_eq!(documents.groups(), ["attention", "projects", "documents", "terminals", "agents"]);
        assert_eq!(documents.route(&request(Role::Document), None, None), ("documents".into(), None));
        assert_eq!(documents.route(&request(Role::Agent), None, None).0, "agents");
        assert_eq!(documents.route(&request(Role::Terminal), None, None).0, "terminals");
        let shared = live("shared-work");
        assert_eq!(shared.route(&request(Role::Document), None, None).0, "work");
        assert_eq!(shared.route(&request(Role::Terminal), None, None).0, "work");
        assert_eq!(shared.route(&request(Role::Agent), None, None).0, "agents");
        let agents = live("agents-centered");
        assert_eq!(agents.groups(), ["attention", "projects", "agents", "documents", "terminals"]);
    }

    #[test]
    fn routing_takes_explicit_then_remembered_then_rules_then_type_then_fallback() {
        let mut live = live("documents-centered");
        live.def.rules = vec![Rule { project: Some("atlas".into()), group: "terminals".into(), ..Rule::default() }];
        let agent = request(Role::Agent);
        assert_eq!(live.route(&agent, Some("projects"), Some("documents")).0, "projects");
        assert_eq!(live.route(&agent, None, Some("documents")).0, "documents");
        assert_eq!(live.route(&agent, None, None).0, "terminals", "the rule matches atlas");
        let other = Request { project: Some("notes"), ..agent };
        assert_eq!(live.route(&other, None, None).0, "agents");
        let (group, notice) = live.route(&other, None, Some("split-9"));
        assert_eq!(group, "agents");
        assert_eq!(notice.as_deref(), Some("its remembered group split-9 no longer exists; opened in agents"));
        live.def.destinations.remove("agent");
        assert_eq!(live.route(&other, None, None).0, "documents", "the fallback group");
    }

    #[test]
    fn validation_refuses_broken_trees_and_warns_of_shadowed_rules() {
        let base = live("documents-centered").def;
        let broken = |change: fn(&mut Definition)| {
            let mut def = base.clone();
            change(&mut def);
            def.validate().unwrap_err()
        };
        assert!(broken(|def| def.root = "nowhere".into()).contains("root"));
        assert!(
            broken(|def| {
                let center = def.nodes.get_mut("center").unwrap();
                center.children.push("ghost".into());
                center.weights.push(1);
            })
            .contains("ghost")
        );
        assert!(broken(|def| def.nodes.get_mut("center").unwrap().weights = vec![1]).contains("2 children"));
        assert!(broken(|def| def.nodes.get_mut("center").unwrap().weights = vec![1, 0]).contains("not positive"));
        assert!(
            broken(|def| {
                let center = def.nodes.get_mut("center").unwrap();
                center.children.push("agents".into());
                center.weights.push(1);
            })
            .contains("two parents")
        );
        assert!(
            broken(|def| {
                def.nodes.insert("stray".into(), Node::group("Stray".into()));
            })
            .contains("reachable")
        );
        assert!(broken(|def| def.fallback_group = "center".into()).contains("not a group"));
        assert!(
            broken(|def| {
                def.destinations.insert("robot".into(), "agents".into());
            })
            .contains("panel type")
        );
        assert!(
            broken(|def| {
                def.destinations.insert("agent".into(), "screen".into());
            })
            .contains("not a group")
        );
        let mut def = base.clone();
        def.rules = vec![
            Rule { workspace: Some("alpha".into()), group: "agents".into(), ..Rule::default() },
            Rule {
                workspace: Some("alpha".into()),
                project: Some("atlas".into()),
                group: "documents".into(),
                ..Rule::default()
            },
        ];
        assert_eq!(def.validate().unwrap(), ["rule 2 is shadowed by rule 1"]);
    }

    #[test]
    fn a_user_file_replaces_layouts_by_name_and_a_broken_one_is_refused() {
        let built_in = Layouts::built_in();
        let text = r#"
            version = 1
            default_layout = "mine"
            focus_mode = false
            [layouts.mine]
            label = "Mine"
            root = "all"
            fallback_group = "all"
            [layouts.mine.nodes.all]
            kind = "group"
        "#;
        let (layouts, warnings) = Layouts::parse(text, Some(&built_in)).unwrap();
        assert_eq!(warnings, Vec::<String>::new());
        assert_eq!(layouts.default_layout, "mine");
        assert!(!layouts.focus_mode && layouts.restore_layout);
        assert_eq!(layouts.layouts.len(), 4);
        assert!(Layouts::parse("version = 1\ndefault_layout = \"none\"", Some(&built_in)).is_err());
        assert!(Layouts::parse("version = 2", Some(&built_in)).is_err());
        assert!(Layouts::parse("version = 1\nsurprise = 1", Some(&built_in)).is_err());
    }

    fn screen(width: u16, height: u16) -> Rect {
        Rect { x: 0, y: 0, width, height }
    }

    fn shown(arranged: &Arranged) -> Vec<&str> {
        arranged.groups.iter().map(|(id, _)| id.as_str()).collect()
    }

    #[test]
    fn groups_fill_the_screen_with_preferred_sizes_and_weights() {
        let live = live("documents-centered");
        let mut auto = BTreeSet::new();
        let arranged = live.arrange(screen(160, 40), "projects", &mut auto);
        assert!(auto.is_empty() && !arranged.maximized);
        assert_eq!(shown(&arranged), ["attention", "projects", "documents", "terminals", "agents"]);
        assert_eq!(arranged.rect("projects").unwrap().width, 38);
        let documents = arranged.rect("documents").unwrap();
        let agents = arranged.rect("agents").unwrap();
        assert_eq!(documents.width + agents.width, 120, "160 less projects and two dividers");
        assert!(documents.width > agents.width);
        assert_eq!(arranged.dividers.len(), 4, "screen ×2, navigation, center");
        // Each divider is the one cell between its two children.
        for divider in &arranged.dividers {
            let (row, rect) = (divider.row, divider.rect);
            if row {
                assert_eq!((rect.width, rect.height), (1, 40));
                assert_eq!(rect.x, divider.start + divider.first_len);
            } else {
                assert_eq!(rect.height, 1);
                assert_eq!(rect.y, divider.start + divider.first_len);
            }
        }
        let attention = arranged.rect("attention").unwrap();
        assert_eq!(attention.bottom() + 1, arranged.rect("projects").unwrap().y);
        assert_eq!(documents.right() + 1, agents.x);
    }

    #[test]
    fn compact_collapse_hides_by_priority_protects_focus_and_restores_with_a_margin() {
        let live = live("documents-centered");
        let mut auto = BTreeSet::new();
        // Too narrow for navigation beside documents and agents.
        let arranged = live.arrange(screen(80, 30), "documents", &mut auto);
        assert_eq!(shown(&arranged), ["documents", "terminals", "agents"]);
        assert_eq!(arranged.auto_hidden, ["navigation"]);
        // Narrower: agents go too, documents and terminals stay.
        let arranged = live.arrange(screen(40, 30), "documents", &mut auto);
        assert_eq!(shown(&arranged), ["documents", "terminals"]);
        // The focused group is protected: focusing projects shows navigation.
        let arranged = live.arrange(screen(40, 30), "projects", &mut auto);
        assert!(shown(&arranged).contains(&"projects"), "{arranged:?}");
        // Too small for anything else: the focused group alone.
        let arranged = live.arrange(screen(20, 30), "agents", &mut auto);
        assert!(arranged.maximized);
        assert_eq!(shown(&arranged), ["agents"]);
        // Space returns: everything comes back, without the saved geometry changing.
        let before = live.def.clone();
        let arranged = live.arrange(screen(160, 40), "agents", &mut auto);
        assert!(auto.is_empty() && arranged.auto_hidden.is_empty());
        assert_eq!(arranged.groups.len(), 5);
        assert_eq!(live.def, before);
    }

    #[test]
    fn a_hidden_area_returns_only_with_room_to_spare() {
        let live = live("documents-centered");
        let mut auto = BTreeSet::new();
        // Find the narrowest width that shows navigation from scratch.
        let threshold = (60..200)
            .find(|width| live.arrange(screen(*width, 30), "documents", &mut BTreeSet::new()).auto_hidden.is_empty())
            .unwrap();
        live.arrange(screen(threshold - 1, 30), "documents", &mut auto);
        assert_eq!(auto.len(), 1);
        // At the threshold, and one cell past, navigation stays hidden: no flicker.
        live.arrange(screen(threshold, 30), "documents", &mut auto);
        live.arrange(screen(threshold + 1, 30), "documents", &mut auto);
        assert_eq!(auto.len(), 1);
        live.arrange(screen(threshold + MARGIN, 30), "documents", &mut auto);
        assert!(auto.is_empty());
    }

    #[test]
    fn manual_collapse_stays_while_space_returns() {
        let mut live = live("documents-centered");
        live.hidden.insert("terminals".into());
        let mut auto = BTreeSet::new();
        let arranged = live.arrange(screen(200, 50), "documents", &mut auto);
        assert!(!shown(&arranged).contains(&"terminals"));
        assert!(arranged.auto_hidden.is_empty(), "a manual collapse is not automatic");
    }

    #[test]
    fn resizing_moves_one_boundary_and_respects_minimums() {
        let mut live = live("documents-centered");
        let arranged = live.arrange(screen(160, 40), "documents", &mut BTreeSet::new());
        let navigation = arranged.dividers.iter().find(|d| d.node == "screen" && d.first == 0).unwrap().clone();
        live.resize(&navigation, 44);
        assert_eq!(live.def.nodes["navigation"].size, Some(44));
        live.resize(&navigation, 2);
        assert_eq!(live.def.nodes["navigation"].size, Some(28), "the projects minimum");
        let arranged = live.arrange(screen(160, 40), "documents", &mut BTreeSet::new());
        let center = arranged.dividers.iter().find(|d| d.node == "screen" && d.first == 1).unwrap().clone();
        let before = arranged.rect("agents").unwrap().width;
        live.resize(&center, center.first_len + 10);
        let after = live.arrange(screen(160, 40), "documents", &mut BTreeSet::new());
        assert_eq!(after.rect("agents").unwrap().width + 10, before);
        assert_eq!(after.rect("projects").unwrap().width, 28, "the other boundary did not move");
    }

    #[test]
    fn splitting_adds_a_group_and_removing_it_restores_the_tree() {
        let mut live = live("documents-centered");
        let before = live.def.clone();
        let below = live.split("documents", false);
        assert_eq!(below, "split-1");
        assert_eq!(live.def.nodes["center"].children, ["documents", "split-1", "terminals"]);
        let right = live.split("agents", true);
        assert_eq!(live.def.nodes["screen"].children, ["navigation", "center", "agents", "split-2"]);
        let boxed = live.split("terminals", true);
        assert_eq!(live.def.nodes["center"].children, ["documents", "split-1", "split-3-box"]);
        live.def.validate().unwrap();
        for id in [below, right, boxed] {
            assert!(live.remove_split(&id));
        }
        assert!(!live.remove_split("documents"), "configured groups stay");
        assert_eq!(live.def.nodes, before.nodes);
    }
}
