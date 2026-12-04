# Changelog

## 2.0.0

- Needs Laravel for Rust 0.2 and MCP for Laravel Rust 2. An application on Laravel for Rust 0.1 stays on version 1 of this package. Nothing else changes: no code or configuration of an application needs to be touched for this package.

All notable changes to this package are documented here. The package follows [semantic versioning](https://semver.org).

## 1.1.0

- The tools for agents need an ability from callers with a token of their own: `tiered-cache.read` for `tiered_cache_stats`. Nothing changes for `MCP_TOKEN` and for `mcp:serve`.
- Needs MCP for Laravel Rust 1.2.

## 1.0.1

The first version numbered as stable. An audit of the package found nothing to fix.

## 0.2.0

- Tools for AI agents through `mcp-for-laravel-rust`: `tiered_cache_stats`.
- An agent skill, installed by `mcp:install`.

## 0.1.0

- The first version: the `tiered` cache driver, with the process's memory in front of a shared store, and invalidation between instances over Redis Pub/Sub.
