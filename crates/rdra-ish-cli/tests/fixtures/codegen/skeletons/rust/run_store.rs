use super::db::{DbError, Tx};
use crate::domain::{MarkWrite, RaisedEvent, RunMark, RunStore};

fn order(mark: &RunMark) -> crate::domain::OrderId {
    let RunMark::ShipOrder { id, .. } = *mark;
    id
}

impl RunStore for Tx<'_> {
    fn write_run_mark(&mut self, write: &MarkWrite) -> Result<bool, DbError> {
        let (MarkWrite::Put { mark, from } | MarkWrite::Delete { mark, from }) = write;
        let at = (self.data.marks.iter()).find(|m| order(m) == order(mark));
        if at.map(RunMark::step) != *from {
            return Ok(false);
        }
        self.data.marks.retain(|m| order(m) != order(mark));
        if let MarkWrite::Put { mark, .. } = write {
            self.data.marks.push(mark.clone());
        }
        Ok(true)
    }

    fn all_run_marks(&mut self) -> Result<Vec<RunMark>, DbError> {
        Ok(self.data.marks.clone())
    }

    fn record_raised_event(&mut self, event: &RaisedEvent) -> Result<(), DbError> {
        self.data.events.push(event.clone());
        Ok(())
    }

    fn has_raised_event(&mut self, event: &RaisedEvent) -> Result<bool, DbError> {
        Ok(self.data.events.contains(event))
    }

    fn all_raised_events(&mut self) -> Result<Vec<RaisedEvent>, DbError> {
        Ok(self.data.events.clone())
    }
}
