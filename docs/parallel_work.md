# Splitting work between agents

When the queue has chunks that don't touch each other (a backend feature and a frontend polish pass, a doc rewrite and a refactor on a different module), spawn one or more agents for the parallel branches and keep working on another yourself.

- The branches must be **file-disjoint or close to it**. Two agents editing the same file clobber each other's changes. If overlap is real, use `isolation: "worktree"` so each agent has its own copy, and merge results yourself.
- **Each agent's prompt must stand alone.** It doesn't see your conversation. Spell out the goal, the relevant files and patterns to mirror, the verification commands to run, and what to report back. Don't say "follow the plan": quote the plan.
- **Prefer one well-scoped agent over many tiny ones.** Spawning has overhead (cold context re-read), so bundle related tasks.
- **Don't delegate the things you'd learn from doing.** Anything where the synthesis is the value (architectural decisions, judgement calls, ambiguous specs) stays with you. Delegate the mechanical parts: wire up these three endpoints exactly like the existing two, run these verification commands, report back.
- **When you launch an agent, keep working.** The notification will arrive. If Y doesn't depend on X, start Y now rather than waiting for X.
