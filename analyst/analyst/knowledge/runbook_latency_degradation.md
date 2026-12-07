# Runbook: Latency degradation from a slow dependency

## Symptoms
Mean and p95 latency rise several-fold while error rate stays modest. Warnings like "Slow response from payment-gateway took <*> ms"
appear. Request volume is normal but thread pools may back up.

## Likely causes
- Third-party or internal downstream (payment gateway, search, auth) degraded.
- Network issues: packet loss, DNS slowness, saturated NAT gateway.
- Garbage-collection pauses or CPU throttling on the service itself.
- Missing timeouts causing cascading slowness.

## Remediation
1. Compare latency per downstream dependency; find the one that regressed.
2. Check the vendor status page and recent network changes.
3. Enable circuit breakers and tighten timeouts; serve cached/stale data where safe.
4. Scale out if the service is CPU-bound; check GC logs.
5. Communicate customer impact if payments or checkout are affected.
