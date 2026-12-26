// Service of tests/codegen_composite_key.rs: an in-memory store around the Rust that `codegen`
// prints for composite_key.rdra, whose maps are keyed by the generated ids. Every commit is one
// call of the generated `commit_writes`. FAULT plants one bug: with half-key an enrollment is
// found by its student alone, and a slot by its course; with withdraw-by-student Withdraw deletes
// every enrollment of the student, which takes two courses to show. tests/codegen_pbt_rust.rs
// runs it too.
#[path = "domain.rs"]
#[allow(dead_code)] // the service uses part of the module
mod domain;
use domain::*;
use std::collections::HashMap;

#[derive(Clone, Default)]
struct Store {
    students: HashMap<StudentId, Student>,
    courses: HashMap<CourseId, CourseRow>,
    enrollments: HashMap<EnrollmentId, EnrollmentRow>,
    slots: HashMap<SlotId, Slot>,
    certificates: HashMap<CertificateId, Certificate>,
    /// The step of the pending Certify run on each enrollment.
    certifying: HashMap<EnrollmentId, u8>,
    enrolled: Vec<EvEnrolled>,
    dropped: Vec<EvDropped>,
}

fn enrollment_id(r: &EnrollmentRow) -> EnrollmentId {
    EnrollmentId { student_id: r.student_id, course_id: r.course_id.clone() }
}

fn slot_id(r: &Slot) -> SlotId {
    SlotId { course_id: r.course_id.clone(), day: r.day, no: r.no, room: r.room.clone() }
}

/// Whether the row a write found, by its tag (`""` for a record), is still what it expects.
fn holds(tag: Option<&'static str>, expected: ExpectedSource) -> bool {
    match expected {
        ExpectedSource::Absent => tag.is_none(),
        ExpectedSource::Present => tag.is_some(),
        ExpectedSource::In { value, .. } => tag == Some(value),
    }
}

impl CommitStore for Store {
    type Error = String;

    fn write_row(&mut self, write: RowWrite) -> Result<bool, String> {
        let (id, row, expected) = match write {
            RowWrite::Put { id, row, expected } => (id, Some(row), expected),
            RowWrite::Delete { id, expected } => (id, None, expected),
        };
        let tag = match &id {
            StoredId::Student(id) => self.students.get(id).map(|_| ""),
            StoredId::Course(id) => self.courses.get(id).map(|r| r.status.as_str()),
            StoredId::Enrollment(id) => self.enrollments.get(id).map(|r| r.status.as_str()),
            StoredId::Slot(id) => self.slots.get(id).map(|_| ""),
            StoredId::Certificate(id) => self.certificates.get(id).map(|_| ""),
        };
        if !holds(tag, expected) {
            return Ok(false);
        }
        match (id, row) {
            (StoredId::Student(id), Some(StoredRow::Student(r))) => std::mem::drop(self.students.insert(id, r)),
            (StoredId::Course(id), Some(StoredRow::Course(r))) => std::mem::drop(self.courses.insert(id, r)),
            (StoredId::Enrollment(id), Some(StoredRow::Enrollment(r))) => {
                assert_eq!(id, enrollment_id(&r));
                self.enrollments.insert(id, r);
            }
            (StoredId::Slot(id), Some(StoredRow::Slot(r))) => {
                assert_eq!(id, slot_id(&r));
                self.slots.insert(id, r);
            }
            (StoredId::Certificate(id), Some(StoredRow::Certificate(r))) => std::mem::drop(self.certificates.insert(id, r)),
            (StoredId::Enrollment(id), None) => std::mem::drop(self.enrollments.remove(&id)),
            (StoredId::Slot(id), None) => std::mem::drop(self.slots.remove(&id)),
            (id, _) => return Err(format!("no such write of {}", id.entity())),
        }
        Ok(true)
    }

    fn write_mark(&mut self, write: MarkWrite) -> Result<bool, String> {
        let delete = matches!(write, MarkWrite::Delete { .. });
        let (MarkWrite::Put { mark, from } | MarkWrite::Delete { mark, from }) = write;
        let RunMark::CertifyEnrollment { id, step } = mark;
        if self.certifying.get(&id).copied() != from {
            return Ok(false);
        }
        if delete {
            self.certifying.remove(&id);
        } else {
            self.certifying.insert(id, step);
        }
        Ok(true)
    }

    fn record_event(&mut self, event: RaisedEvent) -> Result<(), String> {
        match event {
            RaisedEvent::EvEnrolled(e) => self.enrolled.push(e),
            RaisedEvent::EvDropped(e) => self.dropped.push(e),
        }
        Ok(())
    }
}

#[derive(Default)]
struct Service {
    store: Store,
}

/// Whether the bug `name` is planted.
fn fault(name: &str) -> bool {
    std::env::var("FAULT").is_ok_and(|f| f == name)
}

fn not_found(usecase: &'static str, entity: &'static str, id: impl std::fmt::Debug) -> NotFound {
    NotFound { usecase, entity, id: format!("{id:?}") }
}

impl Service {
    fn commit<E: From<CommitFailed>>(&mut self, writes: impl IntoWrites) -> Result<(), E> {
        let saved = self.store.clone();
        commit_writes(&mut self.store, writes).map_err(|e| {
            self.store = saved;
            e.into()
        })
    }

    fn course(&self, id: CourseId, usecase: &'static str) -> Result<Course, NotFound> {
        let row = self.store.courses.get(&id).cloned();
        let row = row.ok_or_else(|| not_found(usecase, "Course", id))?;
        Ok(Course::from_row(row).expect("the store holds valid rows"))
    }

    fn enrollment(&self, id: EnrollmentId, usecase: &'static str) -> Result<Enrollment, NotFound> {
        let row = if fault("half-key") {
            self.store.enrollments.values().find(|r| r.student_id == id.student_id)
        } else {
            self.store.enrollments.get(&id)
        };
        let row = row.cloned().ok_or_else(|| not_found(usecase, "Enrollment", id))?;
        Ok(Enrollment::from_row(row).expect("the store holds valid rows"))
    }

    fn slot(&self, id: SlotId, usecase: &'static str) -> Result<Slot, NotFound> {
        let row = if fault("half-key") {
            self.store.slots.values().find(|r| r.course_id == id.course_id)
        } else {
            self.store.slots.get(&id)
        };
        row.cloned().ok_or_else(|| not_found(usecase, "Slot", id))
    }
}

impl ConformancePort for Service {
    fn seed(&mut self, rows: StoreSnapshot) {
        self.store = Store {
            students: rows.student.into_iter().map(|r| (r.id, r)).collect(),
            courses: rows.course.into_iter().map(|r| (r.code.clone(), r)).collect(),
            enrollments: rows.enrollment.into_iter().map(|r| (enrollment_id(&r), r)).collect(),
            slots: rows.slot.into_iter().map(|r| (slot_id(&r), r)).collect(),
            certificates: rows.certificate.into_iter().map(|r| (r.id, r)).collect(),
            certifying: rows.certify_enrollment_runs.into_iter().map(|m| (m.id, m.step)).collect(),
            enrolled: rows.ev_enrolled,
            dropped: rows.ev_dropped,
        };
    }

    fn snapshot(&mut self) -> StoreSnapshot {
        StoreSnapshot {
            student: self.store.students.values().cloned().collect(),
            course: self.store.courses.values().cloned().collect(),
            enrollment: self.store.enrollments.values().cloned().collect(),
            slot: self.store.slots.values().cloned().collect(),
            certificate: self.store.certificates.values().cloned().collect(),
            certify_enrollment_runs: self
                .store
                .certifying
                .iter()
                .map(|(id, &step)| CertifyEnrollmentRun { id: id.clone(), step })
                .collect(),
            ev_enrolled: self.store.enrolled.clone(),
            ev_dropped: self.store.dropped.clone(),
        }
    }
}

impl CloseUseCase for Service {
    fn prepare_close(&mut self, course: CourseId) -> Result<CloseOutcome, CloseError> {
        run_close(self.course(course, "Close")?)
    }

    fn commit_close(&mut self, write: CloseOutcome) -> Result<(), CloseError> {
        self.commit(write)
    }
}

impl DropUseCase for Service {
    fn prepare_drop(&mut self, enrollment: EnrollmentId) -> Result<DropOutcome, DropError> {
        run_drop(self.enrollment(enrollment, "Drop")?)
    }

    fn commit_drop(&mut self, write: DropOutcome) -> Result<(), DropError> {
        self.commit(write)
    }
}

impl AddStudentUseCase for Service {
    fn prepare_add_student(&mut self, id: StudentId) -> Result<AddStudentResult, AddStudentError> {
        add_student(id)
    }

    fn commit_add_student(&mut self, write: AddStudentResult) -> Result<(), AddStudentError> {
        self.commit(write)
    }
}

impl BookUseCase for Service {
    fn prepare_book(&mut self, course: CourseId, no: i64, room: String) -> Result<BookResult, BookError> {
        book(self.course(course, "Book")?, no, room)
    }

    fn commit_book(&mut self, write: BookResult) -> Result<(), BookError> {
        self.commit(write)
    }
}

impl CancelUseCase for Service {
    fn prepare_cancel(&mut self, slot: SlotId) -> Result<CancelResult, CancelError> {
        cancel(self.slot(slot, "Cancel")?)
    }

    fn commit_cancel(&mut self, write: CancelResult) -> Result<(), CancelError> {
        self.commit(write)
    }
}

impl EnrollUseCase for Service {
    fn prepare_enroll(&mut self, student: StudentId, course: CourseId) -> Result<EnrollResult, EnrollError> {
        let row = self.store.students.get(&student).cloned();
        let row = row.ok_or_else(|| not_found("Enroll", "Student", student))?;
        enroll(row, self.course(course, "Enroll")?)
    }

    fn commit_enroll(&mut self, write: EnrollResult) -> Result<(), EnrollError> {
        self.commit(write)
    }
}

impl GreetUseCase for Service {
    /// The row, then the core, then the raise: the model's order.
    fn prepare_greet(&mut self, enrollment: EnrollmentId, event: EvEnrolled, text: String) -> Result<GreetOutcome, GreetError> {
        let raised = self.store.enrolled.contains(&event);
        let out = run_greet(self.enrollment(enrollment, "Greet")?, event, text)?;
        if raised { Ok(out) } else { Err(NotEnabled { usecase: "Greet" }.into()) }
    }

    fn commit_greet(&mut self, write: GreetOutcome) -> Result<(), GreetError> {
        self.commit(write)
    }
}

impl ArchiveUseCase for Service {
    fn prepare_archive(&mut self, enrollment: EnrollmentId, event: EvDropped) -> Result<ArchiveOutcome, ArchiveError> {
        let raised = self.store.dropped.contains(&event);
        let out = run_archive(self.enrollment(enrollment, "Archive")?, event)?;
        if raised { Ok(out) } else { Err(NotEnabled { usecase: "Archive" }.into()) }
    }

    fn commit_archive(&mut self, write: ArchiveOutcome) -> Result<(), ArchiveError> {
        self.commit(write)
    }
}

impl CertifyUseCase for Service {
    fn prepare_certify1(&mut self, enrollment: EnrollmentId) -> Result<Certify1Outcome, CertifyError> {
        let running = self.store.certifying.contains_key(&enrollment);
        let out = run_certify1(self.enrollment(enrollment, "Certify")?)?;
        if running { Err(NotEnabled { usecase: "Certify" }.into()) } else { Ok(out) }
    }

    fn commit_certify1(&mut self, write: Certify1Outcome) -> Result<(), CertifyError> {
        self.commit(write)
    }

    fn prepare_certify2(&mut self, enrollment: EnrollmentId, id: CertificateId) -> Result<Certify2Result, CertifyError> {
        let step = self.store.certifying.get(&enrollment).copied();
        let out = certify2(CertifyEnrollmentMark1 { id: enrollment }, id)?;
        if step == Some(1) { Ok(out) } else { Err(NotEnabled { usecase: "Certify" }.into()) }
    }

    fn commit_certify2(&mut self, write: Certify2Result) -> Result<(), CertifyError> {
        self.commit(write)
    }
}

impl NoteUseCase for Service {
    fn prepare_note(&mut self, slot: SlotId, text: String) -> Result<NoteResult, NoteError> {
        note(self.slot(slot, "Note")?, text)
    }

    fn commit_note(&mut self, write: NoteResult) -> Result<(), NoteError> {
        self.commit(write)
    }
}

impl OpenCourseUseCase for Service {
    fn prepare_open_course(&mut self, code: CourseId) -> Result<OpenCourseResult, OpenCourseError> {
        open_course(code)
    }

    fn commit_open_course(&mut self, write: OpenCourseResult) -> Result<(), OpenCourseError> {
        self.commit(write)
    }
}

impl WithdrawUseCase for Service {
    fn prepare_withdraw(&mut self, enrollment: EnrollmentId) -> Result<WithdrawOutcome, WithdrawError> {
        run_withdraw(self.enrollment(enrollment, "Withdraw")?)
    }

    fn commit_withdraw(&mut self, write: WithdrawOutcome) -> Result<(), WithdrawError> {
        let before = self.store.enrollments.clone();
        self.commit::<WithdrawError>(write)?;
        if fault("withdraw-by-student") {
            let kept = &self.store.enrollments;
            let gone = before.keys().find(|id| !kept.contains_key(id)).map(|id| id.student_id);
            self.store.enrollments.retain(|id, _| Some(id.student_id) != gone);
        }
        Ok(())
    }
}

fn main() {
    let path = std::env::args().nth(1).expect("the traces file");
    let traces = std::fs::read_to_string(path).expect("reads the traces");
    match conform(Service::default, &traces) {
        Ok(r) => println!("ok {} traces, {} calls, {} refusals", r.traces, r.calls, r.refusals),
        Err(why) => {
            println!("FAIL {why}");
            std::process::exit(1);
        }
    }
}
