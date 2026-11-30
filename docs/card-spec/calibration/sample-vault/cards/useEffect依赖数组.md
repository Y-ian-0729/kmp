---
title: useEffect依赖数组
type: concept
aliases: [deps, dependency array, 依赖数组]
status: 了解中
score: 65
weight: 2.0
due: 2026-08-25
review_count: 0
created: 2026-08-20
verified: false
---
# useEffect依赖数组

## 一句话
依赖对象引用变化使 effect 反复重跑。

## 要点
- 每渲染产生新引用 → effect 重跑
- 死循环解法：依赖字段或 useMemo 稳定引用