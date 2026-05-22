use chrono::{Datelike, Days, NaiveDate};

#[derive(Debug, Clone, Copy)]
pub struct YearCalendar {
    pub year: i32,
    pub start_sunday: NaiveDate,
    pub num_weeks: usize,
}

impl YearCalendar {
    #[must_use]
    pub fn for_year(year: i32) -> Self {
        // (year, 1, 1) and (year, 12, 31) are always valid for any i32 in chrono's supported range.
        #[allow(clippy::expect_used)]
        let jan1 = NaiveDate::from_ymd_opt(year, 1, 1).expect("Jan 1 is always a valid date");
        let days_back_to_sunday = jan1.weekday().num_days_from_sunday();
        let start_sunday = jan1 - Days::new(u64::from(days_back_to_sunday));

        #[allow(clippy::expect_used)]
        let dec31 = NaiveDate::from_ymd_opt(year, 12, 31).expect("Dec 31 is always a valid date");
        let span_days: i64 = (dec31 - start_sunday).num_days();
        // span_days is the offset of Dec 31. Column index of Dec 31 = span_days / 7.
        let dec31_col = usize::try_from(span_days / 7).unwrap_or(0);
        let num_weeks = dec31_col + 1;

        Self {
            year,
            start_sunday,
            num_weeks,
        }
    }

    #[must_use]
    pub fn date_at(&self, row: usize, col: usize) -> NaiveDate {
        let offset = col * 7 + row;
        self.start_sunday + Days::new(offset as u64)
    }

    #[must_use]
    pub fn is_in_year(&self, date: NaiveDate) -> bool {
        date.year() == self.year
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Weekday;

    #[test]
    fn year_2023_starts_on_sunday_jan1() {
        let c = YearCalendar::for_year(2023);
        assert_eq!(c.start_sunday, NaiveDate::from_ymd_opt(2023, 1, 1).unwrap());
        assert_eq!(c.start_sunday.weekday(), Weekday::Sun);
        assert_eq!(c.num_weeks, 53);
    }

    #[test]
    fn year_2024_starts_on_sunday_before_jan1() {
        let c = YearCalendar::for_year(2024);
        assert_eq!(
            c.start_sunday,
            NaiveDate::from_ymd_opt(2023, 12, 31).unwrap()
        );
        assert_eq!(c.start_sunday.weekday(), Weekday::Sun);
        assert_eq!(c.num_weeks, 53);
    }

    #[test]
    fn date_at_row_col_matches() {
        let c = YearCalendar::for_year(2023);
        // (row=0, col=0) is the start sunday.
        assert_eq!(
            c.date_at(0, 0),
            NaiveDate::from_ymd_opt(2023, 1, 1).unwrap()
        );
        // (row=3, col=10) is start_sunday + 73 days = 2023-03-15.
        assert_eq!(
            c.date_at(3, 10),
            NaiveDate::from_ymd_opt(2023, 3, 15).unwrap()
        );
    }

    #[test]
    fn is_in_year_filters_partial_columns() {
        let c = YearCalendar::for_year(2024);
        // start_sunday is 2023-12-31, which is NOT in 2024.
        assert!(!c.is_in_year(c.date_at(0, 0)));
        // Jan 1 2024 = row 1, col 0.
        assert!(c.is_in_year(c.date_at(1, 0)));
    }
}
