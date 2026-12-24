use super::*;

impl PlanBuilder {
    /// Request form or page sizing for a modal sheet (LLP 1212 D3).
    pub fn route_sheet_size(&mut self, route: RoutesId, form: bool, width: Option<f64>) {
        self.plan
            .route_sheet_sizes
            .push(RouteSheetSizesRow { route, form });
        if let Some(width) = width {
            self.plan
                .route_form_widths
                .push(RouteFormWidthsRow { route, width });
        }
    }

    /// Omitted preferences leave the platform defaults in effect (LLP 1212 D3).
    pub fn route_sheet_options(
        &mut self,
        route: RoutesId,
        undimmed: &str,
        edge_attached: bool,
        scroll_expands: Option<bool>,
        width_follows: Option<bool>,
    ) {
        if undimmed.is_empty()
            && !edge_attached
            && scroll_expands.is_none()
            && width_follows.is_none()
        {
            return;
        }
        let preference = |p: Option<bool>| p.map_or(0, |b| u8::from(b) + 1);
        let undimmed = self.str(undimmed);
        self.plan.route_sheet_options.push(RouteSheetOptionsRow {
            route,
            undimmed,
            edge_attached,
            scroll_expands: preference(scroll_expands),
            width_follows: preference(width_follows),
        });
    }

    /// Allow a child sheet to join the selected detail on a supporting host.
    pub fn route_inspector(&mut self, route: RoutesId) {
        self.plan
            .route_inspectors
            .push(RouteInspectorsRow { route });
    }
}
