-- Grid rows are now half a cell tall (see ROWS_PER_CELL in src/widgets/mod.rs), so items
-- can be 1½ cells tall. Positions and heights double to keep every board looking the same.
UPDATE items SET y = y * 2, h = h * 2;
