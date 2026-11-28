-- Arrival times at stops (feature 001b, FR-01, FR-01.5; NET-041).
-- See specs/001b-arrival-departure/data-model.md. Adds one nullable column and changes no row:
-- existing stop times read as an unknown arrival until a snapshot carrying arrivals is loaded.
-- elapsed_seconds keeps its name and stays the departure, because feature 004 reads it.
-- 0007 is held by two unmerged branches (004 and 007); renumber before merging if 0008 is taken
-- (specs/001b-arrival-departure/research.md, R7). Never renumber after merging.

ALTER TABLE stop_times
    ADD COLUMN arrival_elapsed_seconds INTEGER,
    ADD CONSTRAINT stop_times_arrival_in_range
        CHECK (arrival_elapsed_seconds IS NULL OR arrival_elapsed_seconds BETWEEN 0 AND 129600),
    ADD CONSTRAINT stop_times_arrival_not_after_departure
        CHECK (arrival_elapsed_seconds IS NULL OR arrival_elapsed_seconds <= elapsed_seconds);
