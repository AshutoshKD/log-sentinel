# General incident triage

## First five minutes
Acknowledge the alert, assign an incident commander, and decide customer impact. Check recent deploys, config changes and infrastructure events
in the same time window as the anomaly. Prefer reversible actions (rollback, feature-flag off, scale out) over investigation while customers are affected.

## Reading anomaly signals
- Rising error_rate with repeating error templates → a failing dependency or resource exhaustion.
- new_templates greater than zero with a fresh exception name → code regression or new failure mode.
- count collapsing → traffic loss, upstream outage, or broken log shipping.
- mean_latency and p95_latency rising together → slow dependency or saturation.

## Communication
Post status every 15 minutes, record a timeline, and schedule a blameless post-incident review within five working days.
