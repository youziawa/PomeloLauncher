/* 主页 3D 角色多姿态平滑动画（基于 skinview3d FunctionAnimation） */
import { FunctionAnimation } from 'skinview3d'
import type { PlayerObject } from 'skinview3d'

interface PoseTarget {
  headX: number
  headY: number
  headZ: number
  lArmX: number
  lArmZ: number
  rArmX: number
  rArmZ: number
  lLegX: number
  rLegX: number
  bodyY: number
  posY: number
}

const POSE_COUNT = 5
const POSE_DURATION = 5.4

function lerp(cur: number, dst: number, k: number) {
  return cur + (dst - cur) * k
}

function samplePose(poseIdx: number, t: number): PoseTarget {
  const breath = Math.sin(t * 2.1)
  switch (poseIdx % POSE_COUNT) {
    case 0: {
      // 招手打招呼
      const wave = Math.sin(t * 8.5) * 0.34
      return {
        headX: -0.06 + breath * 0.03,
        headY: 0.14 + Math.sin(t * 1.4) * 0.06,
        headZ: -0.1,
        lArmX: 0.12 + breath * 0.05,
        lArmZ: 0.1 + breath * 0.03,
        rArmX: -2.65,
        rArmZ: -0.35 + wave,
        lLegX: -0.06,
        rLegX: 0.08,
        bodyY: 0.18 + Math.sin(t * 0.9) * 0.05,
        posY: breath * 0.25,
      }
    }
    case 1: {
      // 悠闲站立 & 四处张望
      const look = Math.sin(t * 1.15)
      return {
        headX: 0.04 + Math.sin(t * 1.9) * 0.05,
        headY: look * 0.42,
        headZ: look * 0.06,
        lArmX: breath * 0.08,
        lArmZ: 0.09 + breath * 0.03,
        rArmX: -breath * 0.08,
        rArmZ: -0.09 - breath * 0.03,
        lLegX: 0.04,
        rLegX: -0.04,
        bodyY: 0.22 + look * 0.12,
        posY: breath * 0.2,
      }
    }
    case 2: {
      // 自信英雄站姿
      return {
        headX: -0.12 + breath * 0.02,
        headY: 0.2,
        headZ: 0.04,
        lArmX: 0.28,
        lArmZ: 0.42 + breath * 0.04,
        rArmX: 0.24,
        rArmZ: -0.42 - breath * 0.04,
        lLegX: -0.16,
        rLegX: 0.16,
        bodyY: 0.32 + Math.sin(t * 0.8) * 0.06,
        posY: breath * 0.22,
      }
    }
    case 3: {
      // 轻快散步
      const step = Math.sin(t * 4.4)
      return {
        headX: Math.sin(t * 8.8) * 0.04,
        headY: 0.18 + Math.sin(t * 1.3) * 0.1,
        headZ: 0,
        lArmX: -step * 0.58,
        lArmZ: 0.08,
        rArmX: step * 0.58,
        rArmZ: -0.08,
        lLegX: step * 0.54,
        rLegX: -step * 0.54,
        bodyY: 0.26,
        posY: Math.abs(step) * 0.55,
      }
    }
    default: {
      // 欢呼小跳
      const hop = Math.abs(Math.sin(t * 5.2))
      const cheer = Math.sin(t * 7.0) * 0.18
      return {
        headX: -0.15,
        headY: Math.sin(t * 2.2) * 0.14,
        headZ: 0,
        lArmX: -2.75 + cheer,
        lArmZ: 0.28 + cheer * 0.5,
        rArmX: -2.75 - cheer,
        rArmZ: -0.28 - cheer * 0.5,
        lLegX: -hop * 0.24,
        rLegX: hop * 0.24,
        bodyY: 0.16 + Math.sin(t * 1.5) * 0.08,
        posY: hop * 1.6,
      }
    }
  }
}

export interface HomePoseController {
  animation: FunctionAnimation
  nextPose: () => void
}

export function createHomePoseAnimation(): HomePoseController {
  let poseIdx = 0
  let poseElapsed = 0

  const animation = new FunctionAnimation((player: PlayerObject, progress: number, delta: number) => {
    const dt = Math.min(0.1, Math.max(0.001, delta))
    poseElapsed += dt
    if (poseElapsed >= POSE_DURATION) {
      poseElapsed = 0
      poseIdx = (poseIdx + 1) % POSE_COUNT
    }
    const target = samplePose(poseIdx, progress)
    const k = Math.min(1, dt * 7.5)
    const s = player.skin

    s.head.rotation.x = lerp(s.head.rotation.x, target.headX, k)
    s.head.rotation.y = lerp(s.head.rotation.y, target.headY, k)
    s.head.rotation.z = lerp(s.head.rotation.z, target.headZ, k)

    s.leftArm.rotation.x = lerp(s.leftArm.rotation.x, target.lArmX, k)
    s.leftArm.rotation.z = lerp(s.leftArm.rotation.z, target.lArmZ, k)
    s.rightArm.rotation.x = lerp(s.rightArm.rotation.x, target.rArmX, k)
    s.rightArm.rotation.z = lerp(s.rightArm.rotation.z, target.rArmZ, k)

    s.leftLeg.rotation.x = lerp(s.leftLeg.rotation.x, target.lLegX, k)
    s.rightLeg.rotation.x = lerp(s.rightLeg.rotation.x, target.rLegX, k)

    player.rotation.y = lerp(player.rotation.y, target.bodyY, k)
    player.position.y = lerp(player.position.y, target.posY, k)
  })

  return {
    animation,
    nextPose: () => {
      poseIdx = (poseIdx + 1) % POSE_COUNT
      poseElapsed = 0
    },
  }
}
