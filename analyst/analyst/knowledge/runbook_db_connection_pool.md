# Runbook: Database connection pool exhaustion

## Symptoms
Error rate jumps sharply. Log templates such as "Connection pool exhausted for db-primary active=<*> waiting=<*>" and
"Failed to acquire database connection after <*> ms" dominate. Latency of dependent endpoints rises and requests fail with HTTP 500.

## Likely causes
- Slow queries holding connections open (missing index, lock contention, long transactions).
- Connection leak after a release: connections not returned to the pool.
- Traffic surge beyond pool capacity, or pool size misconfigured after a deploy.
- Database failover leaving stale connections.

## Remediation
1. Check active vs. waiting connections on db-primary; confirm pool is saturated.
2. Identify long-running queries (pg_stat_activity / SHOW PROCESSLIST) and kill blockers.
3. If a deploy preceded the spike, roll back and look for leaked connections.
4. Temporarily raise pool size or add read replicas; enable request shedding on non-critical endpoints.
5. Add alerting on pool wait time and pool utilisation above 80%.
