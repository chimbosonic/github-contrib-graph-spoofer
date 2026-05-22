use std::fmt::Write;

pub const ROWS: usize = 7;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grid {
    pub weeks: usize,
    cells: Vec<u8>,
}

impl Grid {
    pub fn new(weeks: usize) -> Self {
        Self {
            weeks,
            cells: vec![0; ROWS * weeks],
        }
    }

    pub fn get(&self, row: usize, col: usize) -> u8 {
        assert!(row < ROWS, "row {row} out of bounds");
        assert!(
            col < self.weeks,
            "col {col} out of bounds (weeks={})",
            self.weeks
        );
        self.cells[col * ROWS + row]
    }

    pub fn set(&mut self, row: usize, col: usize, value: u8) {
        assert!(row < ROWS, "row {row} out of bounds");
        assert!(
            col < self.weeks,
            "col {col} out of bounds (weeks={})",
            self.weeks
        );
        assert!(value <= 4, "intensity {value} out of range 0..=4");
        self.cells[col * ROWS + row] = value;
    }

    pub fn ascii_preview(&self) -> String {
        let glyphs = [' ', '.', ':', '+', '#'];
        let mut out = String::with_capacity((self.weeks + 1) * ROWS);
        for row in 0..ROWS {
            for col in 0..self.weeks {
                let v = self.get(row, col) as usize;
                out.push(glyphs[v.min(4)]);
            }
            out.push('\n');
        }
        out
    }

    /// Photographic negative: replace every cell's intensity with `4 - v`.
    /// Combined with whole-year placement, this turns "lit art on empty graph"
    /// into "fully-lit graph with art as cut-out".
    pub fn invert(&mut self) {
        for cell in &mut self.cells {
            *cell = 4 - *cell;
        }
    }

    pub fn ansi_render(&self) -> String {
        // GitHub-ish 5-level green ramp (background colors via 24-bit ANSI).
        // Levels: 0 #ebedf0, 1 #9be9a8, 2 #40c463, 3 #30a14e, 4 #216e39.
        let palette: [(u8, u8, u8); 5] = [
            (0xeb, 0xed, 0xf0),
            (0x9b, 0xe9, 0xa8),
            (0x40, 0xc4, 0x63),
            (0x30, 0xa1, 0x4e),
            (0x21, 0x6e, 0x39),
        ];
        let mut out = String::new();
        for row in 0..ROWS {
            for col in 0..self.weeks {
                let v = self.get(row, col) as usize;
                let (r, g, b) = palette[v.min(4)];
                let _ = write!(out, "\x1b[48;2;{r};{g};{b}m  ");
            }
            let _ = writeln!(out, "\x1b[0m");
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_set_round_trip() {
        let mut g = Grid::new(5);
        g.set(0, 0, 1);
        g.set(6, 4, 4);
        g.set(3, 2, 2);
        assert_eq!(g.get(0, 0), 1);
        assert_eq!(g.get(6, 4), 4);
        assert_eq!(g.get(3, 2), 2);
        assert_eq!(g.get(1, 1), 0);
    }

    #[test]
    #[should_panic(expected = "row 7 out of bounds")]
    fn set_row_out_of_bounds_panics() {
        let mut g = Grid::new(5);
        g.set(7, 0, 1);
    }

    #[test]
    #[should_panic(expected = "col 5 out of bounds")]
    fn set_col_out_of_bounds_panics() {
        let mut g = Grid::new(5);
        g.set(0, 5, 1);
    }

    #[test]
    #[should_panic(expected = "intensity 5 out of range")]
    fn set_value_out_of_range_panics() {
        let mut g = Grid::new(5);
        g.set(0, 0, 5);
    }

    #[test]
    fn invert_flips_every_cell() {
        let mut g = Grid::new(3);
        g.set(0, 0, 0);
        g.set(0, 1, 1);
        g.set(0, 2, 2);
        g.set(1, 0, 3);
        g.set(1, 1, 4);
        g.invert();
        assert_eq!(g.get(0, 0), 4);
        assert_eq!(g.get(0, 1), 3);
        assert_eq!(g.get(0, 2), 2);
        assert_eq!(g.get(1, 0), 1);
        assert_eq!(g.get(1, 1), 0);
        // Cells never set were 0, should now be 4.
        assert_eq!(g.get(6, 2), 4);
    }

    #[test]
    fn ascii_preview_matches_expected() {
        let mut g = Grid::new(3);
        // top-left dot, middle-middle plus, bottom-right hash
        g.set(0, 0, 1);
        g.set(3, 1, 3);
        g.set(6, 2, 4);
        let expected = ".  \n   \n   \n + \n   \n   \n  #\n";
        assert_eq!(g.ascii_preview(), expected);
    }
}
