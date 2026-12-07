# Runbook: Sudden traffic loss / upstream outage

## Symptoms
Log volume per window collapses (often by 80-95%) and template diversity falls. Messages like "No healthy upstream available" from the
load balancer appear. A silent drop is as dangerous as an error spike.

## Likely causes
- Load balancer or ingress has no healthy backends (failed health checks).
- DNS, certificate expiry, or CDN outage preventing clients from reaching the service.
- Upstream clients crashed or a batch producer stopped.
- Logging pipeline failure (agents down) which only looks like a traffic drop.

## Remediation
1. Verify the logging pipeline itself is healthy before assuming a customer-facing outage.
2. Check load balancer health checks and backend pool membership.
3. Check certificates, DNS and CDN status.
4. Fail over to a secondary region if a regional outage is confirmed.
