package svc

import (
	"context"
	"slices"

	"example.com/shop/domain"
)

type runStore struct {
	marks  []domain.RunMark
	events []domain.RaisedEvent
}

func (s *runStore) WriteMark(_ context.Context, w domain.MarkWrite) (bool, error) {
	i := slices.IndexFunc(s.marks, func(m domain.RunMark) bool { return m.Id == w.Mark.Id })
	at := 0
	if i >= 0 {
		at = s.marks[i].Step
	}
	if w.Delete && at != w.Mark.Step || !w.Delete && at != w.Mark.Step-1 {
		return false, nil
	}
	if i >= 0 {
		s.marks = slices.Delete(s.marks, i, i+1)
	}
	if !w.Delete {
		s.marks = append(s.marks, w.Mark)
	}
	return true, nil
}

func (s *runStore) Marks(context.Context) ([]domain.RunMark, error) { return s.marks, nil }

func (s *runStore) RecordEvent(_ context.Context, e domain.RaisedEvent) error {
	s.events = append(s.events, e)
	return nil
}

func (s *runStore) HasEvent(_ context.Context, e domain.RaisedEvent) (bool, error) {
	return slices.Contains(s.events, e), nil
}

func (s *runStore) Events(context.Context) ([]domain.RaisedEvent, error) { return s.events, nil }
