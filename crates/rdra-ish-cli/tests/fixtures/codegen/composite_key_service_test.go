// Service of tests/codegen_composite_key.rs: an in-memory store around the Go that `codegen`
// prints for composite_key.rdra, whose maps are keyed by the generated ids. Every commit is one
// call of the generated CommitWrites. FAULT plants one bug: with half-key an enrollment is found
// by its student alone, and a slot by its course; with withdraw-by-student Withdraw deletes every
// enrollment of the student, which takes two courses to show. tests/codegen_pbt_go.rs runs it too.
package domain_test

import (
	"context"
	"fmt"
	"os"
	"testing"

	"example.com/domain"
)

// store holds the rows of every entity by their ids, the step of the pending Certify run on each
// enrollment, and the events raised.
type store struct {
	rows       map[domain.StoredId]domain.StoredRow
	certifying map[domain.StoredId]int
	raised     map[domain.RaisedEvent]bool
}

func newStore() *store {
	return &store{map[domain.StoredId]domain.StoredRow{}, map[domain.StoredId]int{}, map[domain.RaisedEvent]bool{}}
}

func (s *store) clone() *store {
	c := newStore()
	for k, v := range s.rows {
		c.rows[k] = v
	}
	for k, v := range s.certifying {
		c.certifying[k] = v
	}
	for k, v := range s.raised {
		c.raised[k] = v
	}
	return c
}

func enrollmentId(r domain.EnrollmentRow) domain.EnrollmentId {
	return domain.EnrollmentId{StudentId: r.StudentId, CourseId: r.CourseId}
}

func slotId(r domain.Slot) domain.SlotId {
	return domain.SlotId{CourseId: r.CourseId, Day: r.Day, No: r.No, Room: r.Room}
}

func (s *store) holds(id domain.StoredId, e domain.ExpectedSource) bool {
	row, ok := s.rows[id]
	if e.Absent || !ok {
		return e.Absent && !ok
	}
	switch r := row.(type) {
	case domain.CourseRow:
		return e.Column == "" || string(r.Status) == e.Value
	case domain.EnrollmentRow:
		return e.Column == "" || string(r.Status) == e.Value
	}
	return true
}

func (s *store) WriteRow(_ context.Context, w domain.RowWrite) (bool, error) {
	if !s.holds(w.Id, w.Expected) {
		return false, nil
	}
	if w.Delete {
		delete(s.rows, w.Id)
	} else {
		s.rows[w.Id] = w.Row
	}
	return true, nil
}

func (s *store) WriteMark(_ context.Context, w domain.MarkWrite) (bool, error) {
	if s.certifying[w.Mark.Id] != w.From {
		return false, nil
	}
	if w.Delete {
		delete(s.certifying, w.Mark.Id)
	} else {
		s.certifying[w.Mark.Id] = w.Mark.Step
	}
	return true, nil
}

func (s *store) RecordEvent(_ context.Context, e domain.RaisedEvent) error {
	s.raised[e] = true
	return nil
}

type service struct {
	s *store
}

// fault reports whether the bug name is planted.
func fault(name string) bool { return os.Getenv("FAULT") == name }

func (sv *service) commit(ctx context.Context, w domain.Committable) error {
	saved := sv.s.clone()
	if err := domain.CommitWrites(ctx, sv.s, w); err != nil {
		sv.s = saved
		return err
	}
	return nil
}

func notFound(usecase, entity string, id any) error {
	return &domain.NotFound{UseCase: usecase, Entity: entity, Id: fmt.Sprint(id)}
}

func (sv *service) course(id domain.CourseId, usecase string) (domain.Course, error) {
	row, ok := sv.s.rows[id].(domain.CourseRow)
	if !ok {
		return nil, notFound(usecase, "Course", id)
	}
	return domain.CourseFromRow(row)
}

func (sv *service) enrollment(id domain.EnrollmentId, usecase string) (domain.Enrollment, error) {
	row, ok := sv.s.rows[id].(domain.EnrollmentRow)
	if fault("half-key") {
		for k, r := range sv.s.rows {
			if k, is := k.(domain.EnrollmentId); is && k.StudentId == id.StudentId {
				row, ok = r.(domain.EnrollmentRow)
			}
		}
	}
	if !ok {
		return nil, notFound(usecase, "Enrollment", id)
	}
	return domain.EnrollmentFromRow(row)
}

func (sv *service) slot(id domain.SlotId, usecase string) (domain.Slot, error) {
	row, ok := sv.s.rows[id].(domain.Slot)
	if fault("half-key") {
		for k, r := range sv.s.rows {
			if k, is := k.(domain.SlotId); is && k.CourseId == id.CourseId {
				row, ok = r.(domain.Slot)
			}
		}
	}
	if !ok {
		return row, notFound(usecase, "Slot", id)
	}
	return row, nil
}

func (sv *service) Seed(_ context.Context, rows domain.StoreSnapshot) error {
	sv.s = newStore()
	for _, r := range rows.Student {
		sv.s.rows[r.Id] = r
	}
	for _, r := range rows.Course {
		sv.s.rows[r.Code] = r
	}
	for _, r := range rows.Enrollment {
		sv.s.rows[enrollmentId(r)] = r
	}
	for _, r := range rows.Slot {
		sv.s.rows[slotId(r)] = r
	}
	for _, r := range rows.Certificate {
		sv.s.rows[r.Id] = r
	}
	for _, m := range rows.CertifyEnrollmentRuns {
		sv.s.certifying[m.Id] = m.Step
	}
	for _, e := range rows.EvEnrolled {
		sv.s.raised[e] = true
	}
	for _, e := range rows.EvDropped {
		sv.s.raised[e] = true
	}
	return nil
}

func (sv *service) Snapshot(context.Context) (domain.StoreSnapshot, error) {
	var snap domain.StoreSnapshot
	for id, row := range sv.s.rows {
		switch r := row.(type) {
		case domain.Student:
			snap.Student = append(snap.Student, r)
		case domain.CourseRow:
			snap.Course = append(snap.Course, r)
		case domain.EnrollmentRow:
			if id != enrollmentId(r) {
				return snap, fmt.Errorf("%v holds the row of %v", id, enrollmentId(r))
			}
			snap.Enrollment = append(snap.Enrollment, r)
		case domain.Slot:
			if id != slotId(r) {
				return snap, fmt.Errorf("%v holds the row of %v", id, slotId(r))
			}
			snap.Slot = append(snap.Slot, r)
		case domain.Certificate:
			snap.Certificate = append(snap.Certificate, r)
		}
	}
	for id, step := range sv.s.certifying {
		snap.CertifyEnrollmentRuns = append(snap.CertifyEnrollmentRuns, domain.CertifyEnrollmentRun{Id: id.(domain.EnrollmentId), Step: step})
	}
	for e := range sv.s.raised {
		switch e := e.(type) {
		case domain.EvEnrolled:
			snap.EvEnrolled = append(snap.EvEnrolled, e)
		case domain.EvDropped:
			snap.EvDropped = append(snap.EvDropped, e)
		}
	}
	return snap, nil
}

func (sv *service) PrepareClose(_ context.Context, id domain.CourseId) (domain.CloseOutcome, error) {
	c, err := sv.course(id, "Close")
	if err != nil {
		return domain.CloseOutcome{}, err
	}
	return domain.RunClose(c)
}

func (sv *service) PrepareDrop(_ context.Context, id domain.EnrollmentId) (domain.DropOutcome, error) {
	e, err := sv.enrollment(id, "Drop")
	if err != nil {
		return domain.DropOutcome{}, err
	}
	return domain.RunDrop(e)
}

func (sv *service) PrepareAddStudent(_ context.Context, id domain.StudentId) (domain.AddStudentResult, error) {
	return domain.AddStudent(id)
}

func (sv *service) PrepareBook(_ context.Context, id domain.CourseId, no int64, room string) (domain.BookResult, error) {
	c, err := sv.course(id, "Book")
	if err != nil {
		return domain.BookResult{}, err
	}
	return domain.Book(c, no, room)
}

func (sv *service) PrepareCancel(_ context.Context, id domain.SlotId) (domain.CancelResult, error) {
	s, err := sv.slot(id, "Cancel")
	if err != nil {
		return domain.CancelResult{}, err
	}
	return domain.Cancel(s)
}

func (sv *service) PrepareEnroll(_ context.Context, student domain.StudentId, course domain.CourseId) (domain.EnrollResult, error) {
	s, ok := sv.s.rows[student].(domain.Student)
	if !ok {
		return domain.EnrollResult{}, notFound("Enroll", "Student", student)
	}
	c, err := sv.course(course, "Enroll")
	if err != nil {
		return domain.EnrollResult{}, err
	}
	return domain.Enroll(s, c)
}

// PrepareGreet checks the row, then the core, then the raise: the model's order.
func (sv *service) PrepareGreet(_ context.Context, id domain.EnrollmentId, ev domain.EvEnrolled, text string) (domain.GreetOutcome, error) {
	e, err := sv.enrollment(id, "Greet")
	if err != nil {
		return domain.GreetOutcome{}, err
	}
	out, err := domain.RunGreet(e, ev, text)
	if err == nil && !sv.s.raised[ev] {
		return domain.GreetOutcome{}, &domain.NotEnabled{UseCase: "Greet"}
	}
	return out, err
}

func (sv *service) PrepareArchive(_ context.Context, id domain.EnrollmentId, ev domain.EvDropped) (domain.ArchiveOutcome, error) {
	e, err := sv.enrollment(id, "Archive")
	if err != nil {
		return domain.ArchiveOutcome{}, err
	}
	out, err := domain.RunArchive(e, ev)
	if err == nil && !sv.s.raised[ev] {
		return domain.ArchiveOutcome{}, &domain.NotEnabled{UseCase: "Archive"}
	}
	return out, err
}

func (sv *service) PrepareCertify1(_ context.Context, id domain.EnrollmentId) (domain.Certify1Outcome, error) {
	e, err := sv.enrollment(id, "Certify")
	if err != nil {
		return domain.Certify1Outcome{}, err
	}
	out, err := domain.RunCertify1(e)
	if err == nil && sv.s.certifying[id] != 0 {
		return domain.Certify1Outcome{}, &domain.NotEnabled{UseCase: "Certify"}
	}
	return out, err
}

func (sv *service) PrepareCertify2(_ context.Context, id domain.EnrollmentId, certificate domain.CertificateId) (domain.Certify2Result, error) {
	out, err := domain.Certify2(domain.CertifyEnrollmentMark1{Id: id}, certificate)
	if err == nil && sv.s.certifying[id] != 1 {
		return domain.Certify2Result{}, &domain.NotEnabled{UseCase: "Certify"}
	}
	return out, err
}

func (sv *service) PrepareNote(_ context.Context, id domain.SlotId, text string) (domain.NoteResult, error) {
	s, err := sv.slot(id, "Note")
	if err != nil {
		return domain.NoteResult{}, err
	}
	return domain.Note(s, text)
}

func (sv *service) PrepareOpenCourse(_ context.Context, code domain.CourseId) (domain.OpenCourseResult, error) {
	return domain.OpenCourse(code)
}

func (sv *service) PrepareWithdraw(_ context.Context, id domain.EnrollmentId) (domain.WithdrawOutcome, error) {
	e, err := sv.enrollment(id, "Withdraw")
	if err != nil {
		return domain.WithdrawOutcome{}, err
	}
	return domain.RunWithdraw(e)
}

func (sv *service) CommitClose(ctx context.Context, w domain.CloseOutcome) error {
	return sv.commit(ctx, w)
}
func (sv *service) CommitDrop(ctx context.Context, w domain.DropOutcome) error {
	return sv.commit(ctx, w)
}
func (sv *service) CommitAddStudent(ctx context.Context, w domain.AddStudentResult) error {
	return sv.commit(ctx, w)
}
func (sv *service) CommitBook(ctx context.Context, w domain.BookResult) error {
	return sv.commit(ctx, w)
}
func (sv *service) CommitCancel(ctx context.Context, w domain.CancelResult) error {
	return sv.commit(ctx, w)
}
func (sv *service) CommitEnroll(ctx context.Context, w domain.EnrollResult) error {
	return sv.commit(ctx, w)
}
func (sv *service) CommitGreet(ctx context.Context, w domain.GreetOutcome) error {
	return sv.commit(ctx, w)
}
func (sv *service) CommitArchive(ctx context.Context, w domain.ArchiveOutcome) error {
	return sv.commit(ctx, w)
}
func (sv *service) CommitCertify1(ctx context.Context, w domain.Certify1Outcome) error {
	return sv.commit(ctx, w)
}
func (sv *service) CommitCertify2(ctx context.Context, w domain.Certify2Result) error {
	return sv.commit(ctx, w)
}
func (sv *service) CommitNote(ctx context.Context, w domain.NoteResult) error {
	return sv.commit(ctx, w)
}
func (sv *service) CommitOpenCourse(ctx context.Context, w domain.OpenCourseResult) error {
	return sv.commit(ctx, w)
}
func (sv *service) CommitWithdraw(ctx context.Context, w domain.WithdrawOutcome) error {
	before := sv.s.clone()
	if err := sv.commit(ctx, w); err != nil {
		return err
	}
	if fault("withdraw-by-student") {
		for gone := range before.rows {
			gone, is := gone.(domain.EnrollmentId)
			if _, kept := sv.s.rows[gone]; !is || kept {
				continue
			}
			for k := range sv.s.rows {
				if k, is := k.(domain.EnrollmentId); is && k.StudentId == gone.StudentId {
					delete(sv.s.rows, k)
				}
			}
		}
	}
	return nil
}

func TestConformance(t *testing.T) {
	traces, err := os.ReadFile(os.Getenv("TRACES"))
	if err != nil {
		t.Fatal(err)
	}
	report, err := domain.Conform(func() domain.ConformancePort { return &service{newStore()} }, string(traces))
	if err != nil {
		t.Fatalf("FAIL %v", err)
	}
	t.Logf("ok %d traces, %d calls, %d refusals", report.Traces, report.Calls, report.Refusals)
}
