"""Regression tests for comparing outcomes without a moving denominator."""
from unittest import TestCase, main
from confirmation import compare


def row(actual, reported):
    return dict(id=8, checks=dict(report=actual), ok=reported)


class Comparison(TestCase):
    def test_lost_task_is_not_a_repaired_confirmation(self):
        old = {'lost': row(True, False), 'fixed': row(True, False),
               'regressed': row(True, True), 'new': row(False, False)}
        new = {'lost': row(False, True), 'fixed': row(True, True),
               'regressed': row(True, False), 'new': row(True, True)}
        result = compare(old, new)
        self.assertEqual(result['common'], 2)
        self.assertEqual(result['confirmed_before'], 1)
        self.assertEqual(result['confirmed_after'], 1)
        self.assertEqual(result['recovered'], ['fixed'])
        self.assertEqual(result['regressed'], ['regressed'])
        self.assertEqual(result['no_longer_achieved'], ['lost'])
        self.assertEqual(result['newly_achieved'], ['new'])
        self.assertEqual(result['false_success_after'], ['lost'])

    def test_only_zero_turn_model_failure_is_eligible(self):
        from metered import no_reply
        base=dict(row(False,False),check_model=True,status="brain_error",
                  transport_hint="connect",turns=0,reported_models=[],steps=[],
                  cost_usd=None,prompt_tokens=None,completion_tokens=None)
        self.assertTrue(no_reply(base))
        self.assertTrue(no_reply(dict(base,transport_hint='unclassified')))
        self.assertFalse(no_reply(dict(base,transport_hint='unclassified',turns=1)))
        for change in [dict(turns=1),dict(steps=[["action","dispatched"]]),
                       dict(cost_usd=.02),dict(ok=True),dict(transport_hint="unknown"),
                       dict(checks=dict(report=True)),dict(reported_models=["other"]),
                       dict(judge_error="missing")]:
            self.assertFalse(no_reply(dict(base,**change)))

    def test_different_tasks_cannot_be_paired(self):
        with self.assertRaises(ValueError):
            compare({'x': row(True, True)}, {'y': row(True, True)})


if __name__ == '__main__':
    main()
