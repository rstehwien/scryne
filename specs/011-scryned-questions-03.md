# Questions for 011-scryned, third pass

The working spec is [011-scryned-spec.md](011-scryned-spec.md); this file keeps
the third clarification pass. Earlier passes:
[01](011-scryned-questions-01.md), [02](011-scryned-questions-02.md). Q20 took
its recommendation and is folded into R3.2 (compatibility levels), R3.4, R4.2,
R6.1 and R10. Clarification is complete. Q20 came from the owner's note on Q16:
"I expect minors will be very common during this time and the first major is
when I'm 'done' and ready to make public. After that majors would be rare."

## Must answer

### Topic: versions during development

#### Q20 - May a 0.x minor break compatibility?
Spec R3.2 lets a minor only add things, so any breaking change needs a new
major. Your note puts the first major at the public release, so development
would be protocol 0.x. During development some changes will break: renaming a
field, or changing what a message means. Under R3.2 as written, each of those
would need a major, which is the thing you want to save for release.

Cargo's rule for 0.x versions fits this: while the major is 0, each minor is
its own compatibility level.

| | Protocol 0.x (development) | Protocol 1.0 and later |
| --- | --- | --- |
| Compatible when | Major and minor both match | Majors match; the lower minor is used |
| A change that breaks | Next minor (0.7 → 0.8) | Next major |
| A change that only adds | Next minor | Next minor |
| Socket name | `scryned-p0.8.sock` | `scryned-p1.sock` |
| `refuse.update` | The side with the lower minor | The side with the lower major |

A new development build then starts its own daemon beside the old one, and
retire (Q16) or stop clears the old one away, as you said you don't mind doing.
Patch numbers in the binary's version (0.8.3) never affect compatibility.

**Recommend:** adopt this rule. The protocol starts at 0.1, and 1.0 marks the
public release.
**If wrong:** every development change stays additive, or development bumps
majors freely and 1.0 loses its meaning as the release marker.
> Decision: Accept recommendation

## How to answer

Put a decision directly under the question:

> Decision: accept recommendation

> Decision: [your answer]

> Question: [what you need first]

An unanswered question stays open and blocks the fold.

Next: `Use the human-gated-spec-driven-ai-development skill to fold-questions from 011-scryned-questions-03.md into 011-scryned-spec.md`
