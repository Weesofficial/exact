//! Authored CSS width media queries (`@media`) as Contract carries them
//! (LLP 1048.003 D3, reopened 2026-11-30, expo/exact#2256).

/// Flag bit: the query has a lower width bound.
pub const MEDIA_HAS_MIN: u8 = 1 << 0;
/// Flag bit: the lower width bound is inclusive (`>=` / `min-width`).
pub const MEDIA_MIN_INCLUSIVE: u8 = 1 << 1;
/// Flag bit: the query has an upper width bound.
pub const MEDIA_HAS_MAX: u8 = 1 << 2;
/// Flag bit: the upper width bound is inclusive (`<=` / `max-width`).
pub const MEDIA_MAX_INCLUSIVE: u8 = 1 << 3;

/// One endpoint of a viewport-width media query, in CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WidthBound {
    /// Threshold in CSS pixels (finite, non-negative).
    pub px: f64,
    /// `true` for `>=` / `<=`, `false` for `>` / `<`.
    pub inclusive: bool,
}

/// Normalized viewport-width interval for a `@media` block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WidthQuery {
    /// Lower viewport-width bound, if any.
    pub min: Option<WidthBound>,
    /// Upper viewport-width bound, if any.
    pub max: Option<WidthBound>,
}

impl WidthQuery {
    /// Returns whether this query has at least one finite, non-negative bound
    /// and a non-empty satisfiable interval.
    pub fn is_valid(&self) -> bool {
        if self.min.is_none() && self.max.is_none() {
            return false;
        }
        if let Some(min) = self.min {
            if !min.px.is_finite() || min.px < 0.0 {
                return false;
            }
        }
        if let Some(max) = self.max {
            if !max.px.is_finite() || max.px < 0.0 {
                return false;
            }
            if max.px == 0.0 && !max.inclusive {
                return false;
            }
        }
        if let (Some(min), Some(max)) = (self.min, self.max) {
            if min.px > max.px {
                return false;
            }
            if min.px == max.px && !(min.inclusive && max.inclusive) {
                return false;
            }
        }
        true
    }

    /// Intersect `self` with another lower bound.
    pub fn tighten_min(&mut self, bound: WidthBound) {
        self.min = Some(match self.min {
            None => bound,
            Some(cur) if bound.px > cur.px => bound,
            Some(cur) if bound.px < cur.px => cur,
            Some(cur) => WidthBound {
                px: cur.px,
                inclusive: cur.inclusive && bound.inclusive,
            },
        });
    }

    /// Intersect `self` with another upper bound.
    pub fn tighten_max(&mut self, bound: WidthBound) {
        self.max = Some(match self.max {
            None => bound,
            Some(cur) if bound.px < cur.px => bound,
            Some(cur) if bound.px > cur.px => cur,
            Some(cur) => WidthBound {
                px: cur.px,
                inclusive: cur.inclusive && bound.inclusive,
            },
        });
    }

    /// Encode this query as `(flags, min_px, max_px)` for `Plan.media`.
    pub fn to_flags(&self) -> (u8, f64, f64) {
        let mut flags = 0u8;
        let mut min_px = 0.0;
        let mut max_px = 0.0;
        if let Some(min) = self.min {
            flags |= MEDIA_HAS_MIN;
            if min.inclusive {
                flags |= MEDIA_MIN_INCLUSIVE;
            }
            min_px = min.px;
        }
        if let Some(max) = self.max {
            flags |= MEDIA_HAS_MAX;
            if max.inclusive {
                flags |= MEDIA_MAX_INCLUSIVE;
            }
            max_px = max.px;
        }
        (flags, min_px, max_px)
    }

    /// Decode `(flags, min_px, max_px)` from `Plan.media`, returning `None` if invalid.
    pub fn from_flags(flags: u8, min_px: f64, max_px: f64) -> Option<Self> {
        if flags & !(MEDIA_HAS_MIN | MEDIA_MIN_INCLUSIVE | MEDIA_HAS_MAX | MEDIA_MAX_INCLUSIVE) != 0
        {
            return None;
        }
        let min = (flags & MEDIA_HAS_MIN != 0).then_some(WidthBound {
            px: min_px,
            inclusive: flags & MEDIA_MIN_INCLUSIVE != 0,
        });
        let max = (flags & MEDIA_HAS_MAX != 0).then_some(WidthBound {
            px: max_px,
            inclusive: flags & MEDIA_MAX_INCLUSIVE != 0,
        });
        let q = Self { min, max };
        q.is_valid().then_some(q)
    }

    /// Whether a viewport of `width` CSS pixels satisfies this query.
    pub fn matches(&self, width: f64) -> bool {
        let min_ok = self.min.is_none_or(|min| {
            if min.inclusive {
                width >= min.px
            } else {
                width > min.px
            }
        });
        let max_ok = self.max.is_none_or(|max| {
            if max.inclusive {
                width <= max.px
            } else {
                width < max.px
            }
        });
        min_ok && max_ok
    }

    /// Canonical CSS media query condition (without the leading `@media `).
    pub fn to_css(&self) -> String {
        if let (Some(min), Some(max)) = (self.min, self.max) {
            if min.px == max.px && min.inclusive && max.inclusive {
                return format!("(width:{}px)", fmt_px(min.px));
            }
        }
        let min_part = self.min.map(|b| {
            if b.inclusive {
                format!("(min-width:{}px)", fmt_px(b.px))
            } else {
                format!("(width > {}px)", fmt_px(b.px))
            }
        });
        let max_part = self.max.map(|b| {
            if b.inclusive {
                format!("(max-width:{}px)", fmt_px(b.px))
            } else {
                format!("(width < {}px)", fmt_px(b.px))
            }
        });
        match (min_part, max_part) {
            (Some(lo), Some(hi)) => format!("{lo} and {hi}"),
            (Some(lo), None) => lo,
            (None, Some(hi)) => hi,
            (None, None) => String::new(),
        }
    }

    /// Parse a canonical condition produced by [`Self::to_css`].
    pub fn parse_canonical(raw: &str) -> Option<Self> {
        let mut q = Self {
            min: None,
            max: None,
        };
        for part in raw.split(" and ") {
            let inner = part.strip_prefix('(')?.strip_suffix(')')?;
            if let Some(v) = inner.strip_prefix("min-width:") {
                let px = parse_px(v)?;
                q.tighten_min(WidthBound {
                    px,
                    inclusive: true,
                });
            } else if let Some(v) = inner.strip_prefix("max-width:") {
                let px = parse_px(v)?;
                q.tighten_max(WidthBound {
                    px,
                    inclusive: true,
                });
            } else if let Some(v) = inner.strip_prefix("width:") {
                let px = parse_px(v)?;
                q.tighten_min(WidthBound {
                    px,
                    inclusive: true,
                });
                q.tighten_max(WidthBound {
                    px,
                    inclusive: true,
                });
            } else if let Some(v) = inner.strip_prefix("width > ") {
                let px = parse_px(v)?;
                q.tighten_min(WidthBound {
                    px,
                    inclusive: false,
                });
            } else {
                let v = inner.strip_prefix("width < ")?;
                let px = parse_px(v)?;
                q.tighten_max(WidthBound {
                    px,
                    inclusive: false,
                });
            }
        }
        q.is_valid().then_some(q)
    }
}

fn fmt_px(px: f64) -> String {
    let v = if px == 0.0 { 0.0 } else { px };
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

fn parse_px(s: &str) -> Option<f64> {
    let num = s.strip_suffix("px")?;
    let v: f64 = num.parse().ok()?;
    (v.is_finite() && v >= 0.0).then_some(v)
}

/// The attribute a `@media` block's row is carried as: `@media <canonical-query> <property>`,
/// a name no author can write as one.
pub fn media_attr(canonical_query: &str, property: &str) -> String {
    format!("@media {canonical_query} {property}")
}

/// A `@media` attribute split into its canonical query (without `@media `) and
/// its style property name; `None` for any other attribute.
pub fn media_of(attr: &str) -> Option<(&str, &str)> {
    let rest = attr.strip_prefix("@media ")?;
    let (query, property) = rest.rsplit_once(' ')?;
    (!query.is_empty() && !property.is_empty()).then_some((query, property))
}

/// The underlying attribute name after stripping any `:state ` or `@media <query> ` qualifier.
pub fn base_attr(attr: &str) -> &str {
    if let Some((_, row)) = crate::state::state_of(attr) {
        return row;
    }
    if let Some((_, row)) = media_of(attr) {
        return row;
    }
    attr
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nan_does_not_match_a_width_bound() {
        let inclusivity = [None, Some(false), Some(true)];
        for min_inclusive in inclusivity {
            for max_inclusive in inclusivity {
                if min_inclusive.is_none() && max_inclusive.is_none() {
                    continue;
                }
                let query = WidthQuery {
                    min: min_inclusive.map(|inclusive| WidthBound {
                        px: 100.0,
                        inclusive,
                    }),
                    max: max_inclusive.map(|inclusive| WidthBound {
                        px: 200.0,
                        inclusive,
                    }),
                };
                assert!(query.matches(150.0), "{query:?}");
                assert!(!query.matches(f64::NAN), "{query:?}");
                if let Some(min) = query.min {
                    let query = WidthQuery {
                        min: Some(WidthBound {
                            px: f64::NAN,
                            ..min
                        }),
                        ..query
                    };
                    assert!(!query.matches(150.0), "{query:?}");
                }
                if let Some(max) = query.max {
                    let query = WidthQuery {
                        max: Some(WidthBound {
                            px: f64::NAN,
                            ..max
                        }),
                        ..query
                    };
                    assert!(!query.matches(150.0), "{query:?}");
                }
            }
        }
    }

    #[test]
    fn width_query_round_trips_css_and_flags() {
        for q in [
            WidthQuery {
                min: Some(WidthBound {
                    px: 900.0,
                    inclusive: true,
                }),
                max: None,
            },
            WidthQuery {
                min: None,
                max: Some(WidthBound {
                    px: 899.5,
                    inclusive: false,
                }),
            },
            WidthQuery {
                min: Some(WidthBound {
                    px: 600.0,
                    inclusive: true,
                }),
                max: Some(WidthBound {
                    px: 1200.0,
                    inclusive: false,
                }),
            },
            WidthQuery {
                min: Some(WidthBound {
                    px: 900.0,
                    inclusive: true,
                }),
                max: Some(WidthBound {
                    px: 900.0,
                    inclusive: true,
                }),
            },
        ] {
            let css = q.to_css();
            assert_eq!(WidthQuery::parse_canonical(&css), Some(q), "{css}");
            let (f, lo, hi) = q.to_flags();
            assert_eq!(WidthQuery::from_flags(f, lo, hi), Some(q));
        }
        assert_eq!(
            media_of(&media_attr(
                "(min-width:600px) and (width < 1200px)",
                "grid-template-columns"
            )),
            Some((
                "(min-width:600px) and (width < 1200px)",
                "grid-template-columns"
            ))
        );
    }
}
