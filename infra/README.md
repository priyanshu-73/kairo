# infra/

How Kairo Cloud runs on real servers.

| Folder | What's inside |
|---|---|
| `docker/` | `docker-compose.dev.yml` (Postgres + Redis for local work) and `service.Dockerfile` (one image per service). |
| `terraform/` | Cloud resources (database, cache, load balancer, secrets). Added in M7. |
| `k8s/` | Deployment manifests. Added in M7. |

**Imagine…** the services are recipes, and `infra/` is the **kitchen layout**: where the ovens (servers), fridges (databases) and doors (load balancers) go.
