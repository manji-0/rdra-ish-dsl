// Service of tests/codegen_composite_key.rs: an in-memory store around the TypeScript that
// `codegen` prints for composite_key.rdra, whose maps are keyed by the generated ids' `key`.
// Every commit is one call of the generated `commitWrites`. FAULT plants one bug: with half-key an
// enrollment is found by its student alone, and a slot by its course; with withdraw-by-student
// Withdraw deletes every enrollment of the student, which takes two courses to show.
// tests/codegen_pbt.rs runs it too.
import * as d from "./domain";

// What the service needs of Node, declared here: the repository installs no @types/node.
declare const require: (module: "node:fs") => { readFileSync: (path: string, encoding: "utf8") => string };
declare const process: { argv: string[]; env: Record<string, string | undefined>; exitCode: number | undefined };
const fs = require("node:fs");

type Tables = {
  students: Map<number, d.Student>;
  courses: Map<string, d.CourseRow>;
  enrollments: Map<string, d.EnrollmentRow>;
  slots: Map<string, d.Slot>;
  certificates: Map<number, d.Certificate>;
  /** The pending Certify run on each enrollment. */
  certifying: Map<string, d.CertifyEnrollmentRun>;
  enrolled: d.EvEnrolled[];
  dropped: d.EvDropped[];
};

const empty = (): Tables => ({
  students: new Map(),
  courses: new Map(),
  enrollments: new Map(),
  slots: new Map(),
  certificates: new Map(),
  certifying: new Map(),
  enrolled: [],
  dropped: [],
});
const copy = (t: Tables): Tables => ({
  students: new Map(t.students),
  courses: new Map(t.courses),
  enrollments: new Map(t.enrollments),
  slots: new Map(t.slots),
  certificates: new Map(t.certificates),
  certifying: new Map(t.certifying),
  enrolled: [...t.enrolled],
  dropped: [...t.dropped],
});
const ok = <T>(value: T): d.Result<T, never> => ({ ok: true, value });
const notEnabled = (usecase: string): d.Result<never, d.NotEnabled> => ({ ok: false, error: { kind: "NotEnabled", usecase } });
const sameEnrollment = (a: d.EnrollmentId, b: d.EnrollmentId): boolean => d.EnrollmentId.key(a) === d.EnrollmentId.key(b);
const notFound = (usecase: string, entity: string, id: unknown): d.Result<never, d.NotFound> => ({
  ok: false,
  error: { kind: "NotFound", usecase, entity, id: JSON.stringify(id) },
});

/** The tag of the row `w` names ("" for a record), or undefined when there is no such row. */
function tag(t: Tables, w: d.RowWrite): string | undefined {
  switch (w.entity) {
    case "Student":
      return t.students.has(w.id) ? "" : undefined;
    case "Course":
      return t.courses.get(w.id)?.status;
    case "Enrollment":
      return t.enrollments.get(d.EnrollmentId.key(w.id))?.status;
    case "Slot":
      return t.slots.has(d.SlotId.key(w.id)) ? "" : undefined;
    case "Certificate":
      return t.certificates.has(w.id) ? "" : undefined;
    default:
      return d.assertNever(w);
  }
}

function holds(t: Tables, w: d.RowWrite): boolean {
  const now = tag(t, w);
  switch (w.expected.kind) {
    case "absent":
      return now === undefined;
    case "present":
      return now !== undefined;
    case "in":
      return now === w.expected.value;
    default:
      return d.assertNever(w.expected);
  }
}

const store = (t: Tables): d.CommitStore<string> => ({
  writeRow: async (w) => {
    if (!holds(t, w)) return ok(false);
    if (w.kind === "delete") {
      if (w.entity === "Enrollment") t.enrollments.delete(d.EnrollmentId.key(w.id));
      if (w.entity === "Slot") t.slots.delete(d.SlotId.key(w.id));
      return ok(true);
    }
    if (w.entity === "Student") t.students.set(w.id, w.row);
    if (w.entity === "Course") t.courses.set(w.id, w.row);
    if (w.entity === "Certificate") t.certificates.set(w.id, w.row);
    // A row holds the columns of its id, so it is one.
    if (w.entity === "Enrollment") t.enrollments.set(d.EnrollmentId.key(w.row), w.row);
    if (w.entity === "Slot") t.slots.set(d.SlotId.key(w.row), w.row);
    return ok(true);
  },
  writeMark: async ({ kind, mark: { id, step }, from }) => {
    const key = d.EnrollmentId.key(id);
    if ((t.certifying.get(key)?.step ?? null) !== from) return ok(false);
    if (kind === "delete") t.certifying.delete(key);
    else t.certifying.set(key, { id, step });
    return ok(true);
  },
  recordEvent: async (e) => {
    if (e.kind === "EvEnrolled") t.enrolled.push(e);
    else t.dropped.push(e);
    return ok(undefined);
  },
});

/** A value the store holds: rows it wrote went through the core, so they parse. */
function stored<T, E>(r: d.Result<T, E>): T {
  if (!r.ok) throw new Error(`the store holds an invalid row: ${JSON.stringify(r.error)}`);
  return r.value;
}

/** Whether the bug `name` is planted. */
const fault = (name: string): boolean => process.env["FAULT"] === name;

function service(): d.ConformancePort {
  let t = empty();
  /** Commits any result's writes in one transaction: the tables as they were come back on an error. */
  const commit = async (writes: d.Writes): Promise<d.Result<void, d.NotEnabled | d.StoreFailed>> => {
    const saved = copy(t);
    const r = await d.commitWrites(store(t), writes);
    if (!r.ok) t = saved;
    return r;
  };
  const course = (id: d.CourseId, usecase: string): d.Result<d.Course, d.NotFound> => {
    const row = t.courses.get(id);
    return row === undefined ? notFound(usecase, "Course", id) : ok(stored(d.Course.fromRow(row)));
  };
  const enrollment = (id: d.EnrollmentId, usecase: string): d.Result<d.Enrollment, d.NotFound> => {
    const row = fault("half-key")
      ? [...t.enrollments.values()].find((r) => r.student_id === id.student_id)
      : t.enrollments.get(d.EnrollmentId.key(id));
    return row === undefined ? notFound(usecase, "Enrollment", id) : ok(stored(d.Enrollment.fromRow(row)));
  };
  const slot = (id: d.SlotId, usecase: string): d.Result<d.Slot, d.NotFound> => {
    const row = fault("half-key") ? [...t.slots.values()].find((r) => r.course_id === id.course_id) : t.slots.get(d.SlotId.key(id));
    return row === undefined ? notFound(usecase, "Slot", id) : ok(row);
  };
  return {
    seed: async (rows) => {
      t = {
        students: new Map(rows.student.map((r) => [r.id, r])),
        courses: new Map(rows.course.map((r) => [r.code, r])),
        enrollments: new Map(rows.enrollment.map((r) => [d.EnrollmentId.key(r), r])),
        slots: new Map(rows.slot.map((r) => [d.SlotId.key(r), r])),
        certificates: new Map(rows.certificate.map((r) => [r.id, r])),
        certifying: new Map(rows.certify_enrollment_runs.map((m) => [d.EnrollmentId.key(m.id), m])),
        enrolled: [...rows.ev_enrolled],
        dropped: [...rows.ev_dropped],
      };
    },
    snapshot: async () => ({
      student: [...t.students.values()],
      course: [...t.courses.values()],
      enrollment: [...t.enrollments.values()],
      slot: [...t.slots.values()],
      certificate: [...t.certificates.values()],
      certify_enrollment_runs: [...t.certifying.values()],
      ev_enrolled: [...t.enrolled],
      ev_dropped: [...t.dropped],
    }),
    prepareClose: async ({ course: id }) => {
      const c = course(id, "Close");
      return c.ok ? d.runClose({ course: c.value }) : c;
    },
    commitClose: (w) => commit(d.CloseOutcome.writes(w)),
    prepareDrop: async ({ enrollment: id }) => {
      const e = enrollment(id, "Drop");
      return e.ok ? d.runDrop({ enrollment: e.value }) : e;
    },
    commitDrop: (w) => commit(d.DropOutcome.writes(w)),
    prepareAddStudent: async ({ studentId }) => d.addStudent({ studentId }),
    commitAddStudent: (w) => commit(d.AddStudentResult.writes(w)),
    prepareBook: async ({ parentCourse: id, slotNo, slotRoom }) => {
      const c = course(id, "Book");
      return c.ok ? d.book({ parentCourse: c.value, slotNo, slotRoom }) : c;
    },
    commitBook: (w) => commit(d.BookResult.writes(w)),
    prepareCancel: async ({ slot: id }) => {
      const s = slot(id, "Cancel");
      return s.ok ? d.cancel({ slot: s.value }) : s;
    },
    commitCancel: (w) => commit(d.CancelResult.writes(w)),
    prepareEnroll: async ({ parentStudent: studentId, parentCourse: courseId }) => {
      const s = t.students.get(studentId);
      if (s === undefined) return notFound("Enroll", "Student", studentId);
      const c = course(courseId, "Enroll");
      return c.ok ? d.enroll({ parentStudent: s, parentCourse: c.value }) : c;
    },
    commitEnroll: (w) => commit(d.EnrollResult.writes(w)),
    // The row, then the core, then the raise: the model's order.
    prepareGreet: async ({ enrollment: id, evEnrolled: ev, enrollmentGreeting }) => {
      const e = enrollment(id, "Greet");
      if (!e.ok) return e;
      const out = d.runGreet({ enrollment: e.value, evEnrolled: ev, enrollmentGreeting });
      const raised = t.enrolled.some((x) => sameEnrollment(x.enrollment_id, ev.enrollment_id));
      return out.ok && !raised ? notEnabled("Greet") : out;
    },
    commitGreet: (w) => commit(d.GreetOutcome.writes(w)),
    prepareArchive: async ({ enrollment: id, evDropped: ev }) => {
      const e = enrollment(id, "Archive");
      if (!e.ok) return e;
      const out = d.runArchive({ enrollment: e.value, evDropped: ev });
      const raised = t.dropped.some((x) => sameEnrollment(x.enrollment_id, ev.enrollment_id));
      return out.ok && !raised ? notEnabled("Archive") : out;
    },
    commitArchive: (w) => commit(d.ArchiveOutcome.writes(w)),
    prepareCertify1: async ({ enrollment: id }) => {
      const e = enrollment(id, "Certify");
      if (!e.ok) return e;
      const out = d.runCertify1({ enrollment: e.value });
      return out.ok && t.certifying.has(d.EnrollmentId.key(id)) ? notEnabled("Certify") : out;
    },
    commitCertify1: (w) => commit(d.Certify1Outcome.writes(w)),
    prepareCertify2: async ({ enrollmentMark: id, certificateId }) => {
      const out = d.certify2({ enrollmentMark: { usecase: "Certify", step: 1, id }, certificateId });
      return out.ok && t.certifying.get(d.EnrollmentId.key(id))?.step !== 1 ? notEnabled("Certify") : out;
    },
    commitCertify2: (w) => commit(d.Certify2Result.writes(w)),
    prepareNote: async ({ slot: id, slotNote }) => {
      const s = slot(id, "Note");
      return s.ok ? d.note({ slot: s.value, slotNote }) : s;
    },
    commitNote: (w) => commit(d.NoteResult.writes(w)),
    prepareOpenCourse: async ({ courseCode }) => d.openCourse({ courseCode }),
    commitOpenCourse: (w) => commit(d.OpenCourseResult.writes(w)),
    prepareWithdraw: async ({ enrollment: id }) => {
      const e = enrollment(id, "Withdraw");
      return e.ok ? d.runWithdraw({ enrollment: e.value }) : e;
    },
    commitWithdraw: async (w) => {
      const before = [...t.enrollments];
      const r = await commit(d.WithdrawOutcome.writes(w));
      if (r.ok && fault("withdraw-by-student")) {
        const gone = before.find(([key]) => !t.enrollments.has(key))?.[1].student_id;
        t.enrollments = new Map([...t.enrollments].filter(([, e]) => e.student_id !== gone));
      }
      return r;
    },
  };
}

async function main(): Promise<void> {
  const path = process.argv[2];
  if (path === undefined) throw new Error("the traces file");
  const traces = fs.readFileSync(path, "utf8");
  const r = await d.conform(service, traces);
  if (r.ok) {
    console.log(`ok ${r.value.traces} traces, ${r.value.calls} calls, ${r.value.refusals} refusals`);
  } else {
    console.log(`FAIL ${r.error}`);
    process.exitCode = 1;
  }
}

void main();
