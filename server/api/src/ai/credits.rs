//! Credits for the built-in AI (port of worker/src/ai/credits.ts). The server alone prices a service, caps
//! its pages and gives it a budget of model calls: a client names the service and (for page-priced ones) the
//! page count, and nothing else.

pub const HOUR_MS: i64 = 3_600_000;
pub const DAY_MS: i64 = 86_400_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    Import,
    Figure,
    /// "Try a stronger model": the same redraw on the server's stronger model, at a higher price.
    FigureStrong,
    Handwriting,
    Alternatives,
    AnswerKey,
    Grade,
    /// D.A.D: write (or rewrite) one MyOpenMath question, with its test-and-repair turns.
    Question,
}

impl Service {
    pub const ALL: [Service; 8] =
        [Service::Import, Service::Figure, Service::FigureStrong, Service::Handwriting, Service::Alternatives, Service::AnswerKey, Service::Grade, Service::Question];

    /// The wire name; anything else is not a service (`isServiceId`).
    pub fn parse(s: &str) -> Option<Service> {
        Some(match s {
            "import" => Service::Import,
            "figure" => Service::Figure,
            "figure_strong" => Service::FigureStrong,
            "handwriting" => Service::Handwriting,
            "alternatives" => Service::Alternatives,
            "answer_key" => Service::AnswerKey,
            "grade" => Service::Grade,
            "question" => Service::Question,
            _ => return None,
        })
    }

    pub fn id(self) -> &'static str {
        match self {
            Service::Import => "import",
            Service::Figure => "figure",
            Service::FigureStrong => "figure_strong",
            Service::Handwriting => "handwriting",
            Service::Alternatives => "alternatives",
            Service::AnswerKey => "answer_key",
            Service::Grade => "grade",
            Service::Question => "question",
        }
    }

    /// Credits charged for a session of `pages` pages (0 for services that take none), before the
    /// monthly free tier (owner's prices, 2026-12-04: import a credit a page, a redraw 2; the stronger
    /// model's redraw 5 on 2026-12-06 and 6 on 2026-12-09, with a dollar cap on its session).
    pub fn credits(self, pages: i64) -> i64 {
        match self {
            Service::Import | Service::Handwriting => pages,
            Service::Figure => 2,
            Service::FigureStrong => 6,
            Service::Alternatives | Service::AnswerKey | Service::Question => 1,
            Service::Grade => 3,
        }
    }

    /// The monthly free tier this service draws on first, if any.
    pub fn free_kind(self) -> Option<FreeKind> {
        match self {
            Service::Import => Some(FreeKind::ImportPages),
            Service::Figure => Some(FreeKind::Redraws),
            _ => None,
        }
    }

    /// Free-tier units a session of `pages` pages would use: a page each for import, one redraw.
    pub fn free_units_wanted(self, pages: i64) -> i64 {
        match self.free_kind() {
            Some(FreeKind::ImportPages) => pages,
            Some(FreeKind::Redraws) => 1,
            None => 0,
        }
    }

    /// The price once `free_units` of the session came from the monthly free tier.
    pub fn credits_after_free(self, pages: i64, free_units: i64) -> i64 {
        match self.free_kind() {
            Some(FreeKind::ImportPages) => (pages - free_units).max(0),
            Some(FreeKind::Redraws) if free_units > 0 => 0,
            _ => self.credits(pages),
        }
    }

    /// A redraw: the client reports whether it fit, and a no fit is not charged.
    pub fn reports_outcome(self) -> bool {
        matches!(self, Service::Figure | Service::FigureStrong)
    }

    pub fn takes_pages(self) -> bool {
        matches!(self, Service::Import | Service::Handwriting | Service::Grade)
    }

    pub fn max_pages(self) -> i64 {
        match self {
            Service::Import | Service::Handwriting => 20,
            Service::Grade => 40,
            _ => 0,
        }
    }

    /// Model calls the session may make. Generous: a page read can retry, redo its picture box and hedge.
    pub fn calls(self, pages: i64) -> i64 {
        match self {
            Service::Import => pages * 40,
            Service::Figure | Service::FigureStrong => 40,
            Service::Handwriting => pages * 4,
            Service::Alternatives | Service::AnswerKey => 12,
            Service::Grade => pages * 6 + 12,
            // Up to 4 engine tests, each reply asked again once if it fails, plus 2 replies that were not a question file.
            Service::Question => 16,
        }
    }

    pub fn ttl_ms(self) -> i64 {
        match self {
            Service::Import => 2 * HOUR_MS,
            Service::Figure | Service::FigureStrong => 30 * 60_000,
            Service::Handwriting | Service::Grade => HOUR_MS,
            Service::Alternatives | Service::AnswerKey => 15 * 60_000,
            Service::Question => 30 * 60_000,
        }
    }
}

/// The price list the app may show (`describeServices`).
pub fn describe_services() -> serde_json::Value {
    let mut m = serde_json::Map::new();
    for s in Service::ALL {
        let pages = if s.takes_pages() { 1 } else { 0 };
        m.insert(
            s.id().into(),
            serde_json::json!({ "credits": s.credits(pages), "per_page": s.takes_pages() && s.credits(2) > s.credits(1), "max_pages": s.max_pages() }),
        );
    }
    serde_json::Value::Object(m)
}

/// A paid monthly plan (owner, 2026-12-06): its credits for each paid period, replacing the last
/// period's. `stripe_price` is the recurring Stripe Price that bills it (deployment config).
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub id: String,
    /// Price in whole US dollars a month.
    pub usd: i64,
    pub credits: i64,
    pub stripe_price: Option<String>,
}

/// Plan A, $5 a month for 125 credits; plan B, $12 a month for 350.
pub fn default_plans() -> Vec<Plan> {
    vec![Plan { id: "a".into(), usd: 5, credits: 125, stripe_price: None }, Plan { id: "b".into(), usd: 12, credits: 350, stripe_price: None }]
}

/// The monthly free tiers (owner, 2026-12-04: 20 import pages and 3 AI redraws a month).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FreeKind {
    ImportPages,
    Redraws,
}

/// Start of the UTC calendar month containing `now`: the free tier comes back here.
pub fn utc_month_start(now: i64) -> i64 {
    let (y, m) = civil_month(now.div_euclid(DAY_MS));
    days_from_civil(y, m, 1) * DAY_MS
}

/// Start of the UTC month after the one containing `now`.
pub fn utc_next_month_start(now: i64) -> i64 {
    let (y, m) = civil_month(now.div_euclid(DAY_MS));
    let (y, m) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    days_from_civil(y, m, 1) * DAY_MS
}

/// (year, month) of a day count since 1970-01-01 (Howard Hinnant's civil_from_days).
fn civil_month(days: i64) -> (i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m)
}

/// Days since 1970-01-01 of a civil date (days_from_civil).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Start of the UTC day containing `now`.
pub fn utc_day_start(now: i64) -> i64 {
    now - now.rem_euclid(DAY_MS)
}


#[cfg(test)]
mod tests {
    use super::*;

    const MON: i64 = 1_792_972_800_000; // Date.UTC(2026, 9, 26): Monday 2026-10-26

    #[test]
    fn the_day_starts_at_utc_midnight() {
        assert_eq!(utc_day_start(MON + 13 * HOUR_MS + 5), MON);
        assert_eq!(utc_day_start(MON), MON);
    }

    #[test]
    fn the_month_starts_on_the_first_utc_and_rolls_over_years() {
        assert_eq!(utc_month_start(MON + 9 * HOUR_MS), 1_790_812_800_000, "Date.UTC(2026, 9, 1)");
        assert_eq!(utc_next_month_start(MON), 1_793_491_200_000, "Date.UTC(2026, 10, 1)");
        assert_eq!(utc_month_start(1_793_491_200_000), 1_793_491_200_000, "the first instant of a month is in it");
        assert_eq!(utc_month_start(1_793_491_200_000 - 1), 1_790_812_800_000, "one ms before is the month before");
        let dec = 1_796_083_200_000; // Date.UTC(2026, 11, 1)
        assert_eq!(utc_month_start(dec + 20 * DAY_MS), dec);
        assert_eq!(utc_next_month_start(dec + 20 * DAY_MS), 1_798_761_600_000, "Date.UTC(2027, 0, 1)");
        assert_eq!(utc_month_start(951_782_400_000), 949_363_200_000, "29 Feb 2000 is in February");
        assert_eq!(utc_next_month_start(951_782_400_000), 951_868_800_000, "and March comes next");
    }

    #[test]
    fn the_owners_prices_and_the_free_tier() {
        assert_eq!((Service::Import.credits(1), Service::Import.credits(7)), (1, 7), "a credit a page");
        assert_eq!((Service::Figure.credits(0), Service::FigureStrong.credits(0)), (2, 6));
        assert_eq!(Service::Import.free_units_wanted(5), 5);
        assert_eq!(Service::Figure.free_units_wanted(0), 1);
        assert_eq!(Service::FigureStrong.free_units_wanted(0), 0, "the stronger model is never free");
        assert_eq!(Service::Import.credits_after_free(5, 3), 2, "free pages first, then a credit a page");
        assert_eq!(Service::Figure.credits_after_free(0, 1), 0);
        assert_eq!(Service::Figure.credits_after_free(0, 0), 2);
        assert_eq!(Service::FigureStrong.credits_after_free(0, 0), 6);
        assert!(Service::Figure.reports_outcome() && Service::FigureStrong.reports_outcome() && !Service::Import.reports_outcome());
        let d = describe_services();
        assert_eq!((&d["import"]["credits"], &d["import"]["per_page"]), (&serde_json::json!(1), &serde_json::json!(true)));
        assert_eq!((&d["figure"]["credits"], &d["figure_strong"]["credits"]), (&serde_json::json!(2), &serde_json::json!(6)));
    }

    #[test]
    fn prices_match_the_worker() {
        assert_eq!(Service::Handwriting.credits(5), 5, "one credit a page");
        assert_eq!(Service::Import.credits(7), 7, "import is a credit a page now (owner, 2026-12-04)");
        assert_eq!(Service::Grade.credits(10), 3);
        assert_eq!((Service::Import.calls(3), Service::Handwriting.calls(3), Service::Grade.calls(10)), (120, 12, 72));
        assert_eq!((Service::Figure.calls(0), Service::Figure.ttl_ms()), (40, 30 * 60_000));
        assert_eq!((Service::Import.max_pages(), Service::Grade.max_pages(), Service::Figure.max_pages()), (20, 40, 0));
        assert!(Service::Import.takes_pages() && !Service::Figure.takes_pages());
    }

    #[test]
    fn a_dad_question_costs_one_credit_and_has_room_for_its_repairs() {
        let q = Service::parse("question").unwrap();
        assert_eq!((q.id(), q.credits(0), q.takes_pages(), q.max_pages()), ("question", 1, false, 0));
        assert_eq!((q.calls(0), q.ttl_ms()), (16, 30 * 60_000));
        assert_eq!(describe_services()["question"], serde_json::json!({ "credits": 1, "per_page": false, "max_pages": 0 }));
    }

    #[test]
    fn only_the_eight_wire_names_parse() {
        for s in Service::ALL {
            assert_eq!(Service::parse(s.id()), Some(s));
        }
        for bad in ["", "Import", "toString", "__proto__", "answer-key"] {
            assert_eq!(Service::parse(bad), None, "{bad}");
        }
    }
}
