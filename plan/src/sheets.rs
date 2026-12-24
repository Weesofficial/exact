use crate::{Plan, PlanError, RoutePresentation};

impl crate::RouteSheetOptionsRow {
    /// Whether a scroll toward the top should expand the sheet first.
    pub fn scroll_expands(&self) -> Option<bool> {
        Self::preference(self.scroll_expands)
    }

    /// Whether an edge-attached sheet follows the controller’s preferred width.
    pub fn width_follows(&self) -> Option<bool> {
        Self::preference(self.width_follows)
    }

    fn preference(value: u8) -> Option<bool> {
        (value != 0).then_some(value == 2)
    }
}

impl Plan {
    /// A compiler-owned viewport record. Its sole field names a zero-based split row.
    pub const SPLIT_READ: &str = "@splitCollapsed";

    /// Whether the app reads the collapse decision of any declared split.
    pub fn reads_split(&self) -> bool {
        self.resources
            .iter()
            .any(|r| self.str(self.type_(r.ty).name) == Self::SPLIT_READ)
    }

    /// A split query cannot grant a presenter access to other viewport fields.
    pub fn split_source(&self, source: crate::StrId) -> bool {
        if self.str(source) != "exactViewport" {
            return false;
        }
        let mut found = false;
        for r in self.resources.iter().filter(|r| r.source == source) {
            if self.str(self.type_(r.ty).name) != Self::SPLIT_READ {
                return false;
            }
            found = true;
        }
        found
    }

    /// Guidance for targets without a split reader.
    pub const SPLIT_REMEDY: &str = "This host cannot read splitCollapsed. Use empty= for the initial detail or a host bridge for the split state.";

    /// The authored order is stable even when the host sorts the stops by height.
    pub fn sheet_stops(&self, route: &crate::RoutesRow) -> impl Iterator<Item = &str> {
        self.str(route.detents)
            .split(|c: char| c == ',' || c.is_ascii_whitespace())
            .filter(|s| !s.is_empty())
    }

    /// Only an unambiguous request can select a stop.
    pub fn sheet_stop(&self, route: &crate::RoutesRow, word: &str) -> Option<usize> {
        let mut stops = self.sheet_stops(route);
        let declared = stops.position(|s| s == word)?;
        (!stops.any(|s| s == word)).then_some(declared)
    }

    /// Presentations and their optional widths in route order.
    pub fn sheet_sizes(&self) -> impl Iterator<Item = (crate::RoutesId, bool, Option<f64>)> + '_ {
        let mut widths = self.route_form_widths.iter().peekable();
        self.route_sheet_sizes.iter().map(move |size| {
            let width = widths.next_if(|w| w.route == size.route).map(|w| w.width);
            (size.route, size.form, width)
        })
    }

    pub(super) fn validate_sheet_routes(&self) -> Result<(), PlanError> {
        for (i, request) in self.route_inspectors.iter().enumerate() {
            let slot = request.route.0;
            if !self
                .routes
                .get(slot as usize)
                .is_some_and(|r| r.parent.is_some() && r.presentation == RoutePresentation::Sheet)
                || (i > 0 && self.route_inspectors[i - 1].route.0 >= slot)
            {
                return Err(PlanError::BadReference {
                    table: "route_inspectors",
                    row: i as u32,
                    field: "route",
                });
            }
        }
        let mut inspectors = self.route_inspectors.iter().map(|i| i.route.0).peekable();
        for (i, size) in self.route_sheet_sizes.iter().enumerate() {
            let slot = size.route.0;
            while inspectors.next_if(|id| *id < slot).is_some() {}
            if !self.routes.get(slot as usize).is_some_and(|r| {
                matches!(
                    r.presentation,
                    RoutePresentation::Sheet | RoutePresentation::ModalOnCompact
                )
            }) || (i > 0 && self.route_sheet_sizes[i - 1].route.0 >= slot)
                || inspectors.peek() == Some(&slot)
            {
                return Err(PlanError::BadReference {
                    table: "route_sheet_sizes",
                    row: i as u32,
                    field: "route",
                });
            }
        }
        let mut forms = self.route_sheet_sizes.iter().filter(|s| s.form).peekable();
        for (i, row) in self.route_form_widths.iter().enumerate() {
            while forms.next_if(|s| s.route.0 < row.route.0).is_some() {}
            if row.width <= 0. || forms.next_if(|s| s.route == row.route).is_none() {
                return Err(PlanError::BadReference {
                    table: "route_form_widths",
                    row: i as u32,
                    field: "width",
                });
            }
        }
        for (i, options) in self.route_sheet_options.iter().enumerate() {
            let slot = options.route.0;
            let limit = self.str(options.undimmed);
            let valid = self.routes.get(slot as usize).is_some_and(|r| {
                matches!(
                    r.presentation,
                    RoutePresentation::Sheet | RoutePresentation::ModalOnCompact
                ) && options.scroll_expands <= 2
                    && options.width_follows <= 2
                    && if limit.is_empty() {
                        options.edge_attached
                            || options.scroll_expands != 0
                            || options.width_follows != 0
                    } else {
                        self.sheet_stop(r, limit).is_some()
                    }
            });
            if !valid
                || (i > 0 && self.route_sheet_options[i - 1].route.0 >= slot)
                || self
                    .route_inspectors
                    .binary_search_by_key(&slot, |i| i.route.0)
                    .is_ok()
            {
                return Err(PlanError::BadReference {
                    table: "route_sheet_options",
                    row: i as u32,
                    field: "route",
                });
            }
        }
        Ok(())
    }
}
