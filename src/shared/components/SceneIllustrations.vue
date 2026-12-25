<template>
  <div class="scene-illustration" :class="[`type--${type}`, `scene--${scene}`, { 'is-active': active }]">
    <!-- ==================== PDF CROP / WATERMARK ==================== -->
    <template v-if="scene === 'pdf-crop' || scene === 'pdf-watermark'">
      <svg v-if="type === 'source'" viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <rect
          x="14"
          y="10"
          width="72"
          height="100"
          rx="6"
          fill="var(--docsy-surface-elevated)"
          stroke="var(--docsy-border-strong)"
          stroke-width="2"
        />
        <path
          d="M 24 40 H 76 M 24 52 H 68 M 24 64 H 72 M 24 76 H 62"
          stroke="var(--docsy-border-strong)"
          stroke-width="2.6"
          stroke-linecap="round"
        />
        <rect
          class="svg-marquee-march"
          x="22"
          y="30"
          width="56"
          height="56"
          rx="3"
          fill="color-mix(in srgb, var(--docsy-accent-soft) 45%, transparent)"
          stroke="var(--docsy-accent)"
          stroke-width="2"
          stroke-dasharray="4 3"
        />
        <g class="svg-corners-breathe" stroke="var(--docsy-primary)" stroke-width="2.4" stroke-linecap="round">
          <path d="M 19 37 V 28 H 28 M 72 28 H 81 V 37 M 19 79 V 88 H 28 M 72 88 H 81 V 79" />
        </g>
      </svg>
      <svg v-else viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <rect
          x="18"
          y="16"
          width="64"
          height="82"
          rx="6"
          fill="var(--docsy-surface-elevated)"
          stroke="var(--docsy-primary)"
          stroke-width="2"
        />
        <rect
          x="25"
          y="25"
          width="50"
          height="46"
          rx="3"
          fill="var(--docsy-primary-soft)"
          stroke="var(--docsy-primary)"
          stroke-width="1.2"
        />
        <path
          d="M 31 37 H 69 M 31 48 H 62 M 31 59 H 66"
          stroke="var(--docsy-primary)"
          stroke-width="2.6"
          stroke-linecap="round"
        />
        <circle
          cx="50"
          cy="84"
          r="9"
          fill="var(--docsy-success-soft)"
          stroke="var(--docsy-success)"
          stroke-width="1.5"
        />
        <path
          class="svg-check-draw"
          pathLength="1"
          d="M 45.5 84 L 48.5 87 L 55 80.5"
          stroke="var(--docsy-success)"
          stroke-width="2.2"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
      </svg>
    </template>

    <!-- ==================== PDF UNLOCK ==================== -->
    <template v-else-if="scene === 'pdf-unlock'">
      <svg v-if="type === 'source'" viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <rect
          x="14"
          y="10"
          width="72"
          height="100"
          rx="6"
          fill="var(--docsy-surface-muted)"
          stroke="var(--docsy-border-strong)"
          stroke-width="2"
        />
        <path
          d="M 64,10 L 86,32 L 64,32 Z"
          fill="var(--docsy-surface-active)"
          stroke="var(--docsy-border-strong)"
          stroke-width="1.5"
        />
        <line
          x1="24"
          y1="42"
          x2="60"
          y2="42"
          stroke="var(--docsy-border-strong)"
          stroke-width="3"
          stroke-linecap="round"
        />
        <line
          x1="24"
          y1="52"
          x2="52"
          y2="52"
          stroke="var(--docsy-border-strong)"
          stroke-width="3"
          stroke-linecap="round"
        />
        <line
          x1="24"
          y1="62"
          x2="48"
          y2="62"
          stroke="var(--docsy-border-strong)"
          stroke-width="3"
          stroke-linecap="round"
        />
        <g class="padlock-group" transform="translate(34, 58)">
          <path
            class="svg-shackle-lift"
            d="M 8,14 V 8 C 8,3.6 11.6,0 16,0 C 20.4,0 24,3.6 24,8 V 14"
            stroke="var(--docsy-accent)"
            stroke-width="3"
            stroke-linecap="round"
          />
          <rect
            x="2"
            y="14"
            width="28"
            height="22"
            rx="5"
            fill="var(--docsy-accent-soft)"
            stroke="var(--docsy-accent)"
            stroke-width="2"
          />
          <circle cx="16" cy="23.5" r="2.6" fill="var(--docsy-accent)" />
          <line x1="16" y1="26" x2="16" y2="30" stroke="var(--docsy-accent)" stroke-width="2" stroke-linecap="round" />
        </g>
      </svg>
      <svg v-else viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <rect
          x="14"
          y="10"
          width="72"
          height="100"
          rx="6"
          fill="var(--docsy-surface-elevated)"
          stroke="var(--docsy-success)"
          stroke-width="2"
        />
        <path
          d="M 64,10 L 86,32 L 64,32 Z"
          fill="var(--docsy-success-soft)"
          stroke="var(--docsy-success)"
          stroke-width="1.5"
        />
        <line
          x1="24"
          y1="42"
          x2="74"
          y2="42"
          stroke="var(--docsy-primary-soft)"
          stroke-width="3"
          stroke-linecap="round"
        />
        <line
          x1="24"
          y1="52"
          x2="66"
          y2="52"
          stroke="var(--docsy-primary-soft)"
          stroke-width="3"
          stroke-linecap="round"
        />
        <line
          x1="24"
          y1="62"
          x2="70"
          y2="62"
          stroke="var(--docsy-primary-soft)"
          stroke-width="3"
          stroke-linecap="round"
        />
        <g class="svg-float-gentle" transform="translate(34, 60)">
          <path d="M 16,2 L 28,6 V 16 C 28,24 16,30 16,30 C 16,30 4,24 4,16 V 6 Z" fill="var(--docsy-success)" />
          <path
            class="svg-check-draw"
            pathLength="1"
            d="M 10,16 L 14,20 L 22,12"
            stroke="var(--docsy-surface-elevated)"
            stroke-width="2.5"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </g>
        <circle cx="76" cy="74" r="2.2" fill="var(--docsy-accent)" class="sparkle-dot" />
        <circle cx="22" cy="78" r="1.8" fill="var(--docsy-success)" class="sparkle-dot sparkle-dot--delay" />
      </svg>
    </template>

    <!-- ==================== PDF MERGE ==================== -->
    <template v-else-if="scene === 'pdf-merge'">
      <svg v-if="type === 'source'" viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <g class="svg-merge-sheet-a">
          <rect
            x="10"
            y="24"
            width="60"
            height="82"
            rx="5"
            fill="var(--docsy-accent-soft)"
            stroke="var(--docsy-accent)"
            stroke-width="1.5"
            transform="rotate(-6 10 24)"
          />
        </g>
        <g class="svg-merge-sheet-b">
          <rect
            x="24"
            y="16"
            width="60"
            height="82"
            rx="5"
            fill="var(--docsy-primary-soft)"
            stroke="var(--docsy-primary)"
            stroke-width="1.5"
            transform="rotate(4 24 16)"
          />
        </g>
        <rect
          x="18"
          y="20"
          width="64"
          height="84"
          rx="5"
          fill="var(--docsy-surface-elevated)"
          stroke="var(--docsy-primary)"
          stroke-width="2"
        />
        <line
          x1="26"
          y1="36"
          x2="68"
          y2="36"
          stroke="var(--docsy-border-strong)"
          stroke-width="3"
          stroke-linecap="round"
        />
        <line
          x1="26"
          y1="46"
          x2="56"
          y2="46"
          stroke="var(--docsy-border-strong)"
          stroke-width="3"
          stroke-linecap="round"
        />
        <line
          x1="26"
          y1="56"
          x2="72"
          y2="56"
          stroke="var(--docsy-border-strong)"
          stroke-width="3"
          stroke-linecap="round"
        />
        <rect x="42" y="14" width="16" height="10" rx="3" fill="var(--docsy-primary)" />
        <circle cx="50" cy="19" r="2" fill="var(--docsy-surface-elevated)" />
      </svg>
      <svg v-else viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <rect
          x="18"
          y="12"
          width="68"
          height="96"
          rx="5"
          fill="var(--docsy-surface-elevated)"
          stroke="var(--docsy-primary)"
          stroke-width="2"
        />
        <rect x="18" y="12" width="11" height="96" rx="3" fill="var(--docsy-primary)" />
        <line
          class="svg-spine-stitch"
          x1="23.5"
          y1="20"
          x2="23.5"
          y2="100"
          stroke="var(--docsy-accent-light)"
          stroke-width="1.6"
          stroke-dasharray="3 3"
        />
        <path class="svg-ribbon-sway" d="M 62,12 V 38 L 68,32 L 74,38 V 12 Z" fill="var(--docsy-accent)" />
        <line x1="36" y1="34" x2="56" y2="34" stroke="var(--docsy-primary)" stroke-width="3" stroke-linecap="round" />
        <line
          x1="36"
          y1="46"
          x2="76"
          y2="46"
          stroke="var(--docsy-border-strong)"
          stroke-width="2.5"
          stroke-linecap="round"
        />
        <line
          x1="36"
          y1="56"
          x2="72"
          y2="56"
          stroke="var(--docsy-border-strong)"
          stroke-width="2.5"
          stroke-linecap="round"
        />
        <line
          x1="36"
          y1="66"
          x2="68"
          y2="66"
          stroke="var(--docsy-border-strong)"
          stroke-width="2.5"
          stroke-linecap="round"
        />
        <circle
          cx="56"
          cy="86"
          r="10.5"
          fill="var(--docsy-accent-soft)"
          stroke="var(--docsy-accent)"
          stroke-width="1.5"
        />
        <text x="56" y="89.5" font-size="7.5" font-weight="bold" fill="var(--docsy-accent)" text-anchor="middle">
          合订
        </text>
      </svg>
    </template>

    <!-- ==================== PDF SPLIT ==================== -->
    <template v-else-if="scene === 'pdf-split'">
      <svg v-if="type === 'source'" viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <rect
          x="18"
          y="10"
          width="64"
          height="100"
          rx="5"
          fill="var(--docsy-surface-elevated)"
          stroke="var(--docsy-border-strong)"
          stroke-width="2"
        />
        <line
          x1="28"
          y1="26"
          x2="68"
          y2="26"
          stroke="var(--docsy-border-strong)"
          stroke-width="2.6"
          stroke-linecap="round"
        />
        <line
          x1="28"
          y1="36"
          x2="62"
          y2="36"
          stroke="var(--docsy-border-strong)"
          stroke-width="2.6"
          stroke-linecap="round"
        />
        <line
          x1="28"
          y1="46"
          x2="54"
          y2="46"
          stroke="var(--docsy-border-strong)"
          stroke-width="2.6"
          stroke-linecap="round"
        />
        <line
          class="svg-marquee-march"
          x1="12"
          y1="60"
          x2="88"
          y2="60"
          stroke="var(--docsy-accent)"
          stroke-width="2"
          stroke-dasharray="4 3"
        />
        <g class="svg-scissor-snip" transform="translate(72, 51)">
          <circle cx="5" cy="4" r="3" stroke="var(--docsy-accent)" stroke-width="1.6" />
          <circle cx="5" cy="14" r="3" stroke="var(--docsy-accent)" stroke-width="1.6" />
          <path
            d="M 7.5 5.5 L 17 12 M 7.5 12.5 L 17 6"
            stroke="var(--docsy-accent)"
            stroke-width="1.8"
            stroke-linecap="round"
          />
        </g>
        <line
          x1="28"
          y1="74"
          x2="70"
          y2="74"
          stroke="var(--docsy-border-strong)"
          stroke-width="2.6"
          stroke-linecap="round"
        />
        <line
          x1="28"
          y1="84"
          x2="60"
          y2="84"
          stroke="var(--docsy-border-strong)"
          stroke-width="2.6"
          stroke-linecap="round"
        />
        <line
          x1="28"
          y1="94"
          x2="66"
          y2="94"
          stroke="var(--docsy-border-strong)"
          stroke-width="2.6"
          stroke-linecap="round"
        />
      </svg>
      <svg v-else viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <g class="svg-split-upper">
          <rect
            x="16"
            y="12"
            width="68"
            height="42"
            rx="5"
            fill="var(--docsy-surface-elevated)"
            stroke="var(--docsy-primary)"
            stroke-width="2"
          />
          <rect x="23" y="19" width="22" height="10" rx="3" fill="var(--docsy-primary-soft)" />
          <text x="34" y="26.5" font-size="6.5" font-weight="bold" fill="var(--docsy-primary)" text-anchor="middle">
            01
          </text>
          <line
            x1="23"
            y1="36"
            x2="72"
            y2="36"
            stroke="var(--docsy-border-strong)"
            stroke-width="2.4"
            stroke-linecap="round"
          />
          <line
            x1="23"
            y1="44"
            x2="58"
            y2="44"
            stroke="var(--docsy-border-strong)"
            stroke-width="2.4"
            stroke-linecap="round"
          />
        </g>
        <g class="svg-split-lower">
          <rect
            x="16"
            y="66"
            width="68"
            height="42"
            rx="5"
            fill="var(--docsy-surface-elevated)"
            stroke="var(--docsy-accent)"
            stroke-width="2"
          />
          <rect x="23" y="73" width="22" height="10" rx="3" fill="var(--docsy-accent-soft)" />
          <text x="34" y="80.5" font-size="6.5" font-weight="bold" fill="var(--docsy-accent)" text-anchor="middle">
            02
          </text>
          <line
            x1="23"
            y1="90"
            x2="72"
            y2="90"
            stroke="var(--docsy-border-strong)"
            stroke-width="2.4"
            stroke-linecap="round"
          />
          <line
            x1="23"
            y1="98"
            x2="62"
            y2="98"
            stroke="var(--docsy-border-strong)"
            stroke-width="2.4"
            stroke-linecap="round"
          />
        </g>
      </svg>
    </template>

    <!-- ==================== PDF EXTRACT ==================== -->
    <template v-else-if="scene === 'pdf-extract'">
      <svg v-if="type === 'source'" viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <rect
          x="14"
          y="22"
          width="58"
          height="84"
          rx="5"
          fill="var(--docsy-surface-muted)"
          stroke="var(--docsy-border-strong)"
          stroke-width="1.6"
        />
        <rect
          x="20"
          y="16"
          width="58"
          height="84"
          rx="5"
          fill="var(--docsy-surface-elevated)"
          stroke="var(--docsy-border-strong)"
          stroke-width="1.6"
        />
        <g class="svg-extract-lift">
          <rect
            x="28"
            y="10"
            width="58"
            height="84"
            rx="5"
            fill="var(--docsy-surface-elevated)"
            stroke="var(--docsy-primary)"
            stroke-width="2"
          />
          <rect x="35" y="18" width="26" height="11" rx="3" fill="var(--docsy-primary-soft)" />
          <text x="48" y="26" font-size="6.5" font-weight="bold" fill="var(--docsy-primary)" text-anchor="middle">
            P.3-5
          </text>
          <line
            x1="35"
            y1="38"
            x2="76"
            y2="38"
            stroke="var(--docsy-primary)"
            stroke-width="2.5"
            stroke-linecap="round"
          />
          <line
            x1="35"
            y1="49"
            x2="70"
            y2="49"
            stroke="var(--docsy-border-strong)"
            stroke-width="2.5"
            stroke-linecap="round"
          />
          <line
            x1="35"
            y1="60"
            x2="64"
            y2="60"
            stroke="var(--docsy-border-strong)"
            stroke-width="2.5"
            stroke-linecap="round"
          />
        </g>
      </svg>
      <svg v-else viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <rect
          x="16"
          y="12"
          width="68"
          height="96"
          rx="6"
          fill="var(--docsy-surface-elevated)"
          stroke="var(--docsy-primary)"
          stroke-width="2"
        />
        <rect
          x="24"
          y="22"
          width="32"
          height="12"
          rx="3"
          fill="var(--docsy-accent-soft)"
          stroke="var(--docsy-accent)"
          stroke-width="1"
        />
        <text x="40" y="30.5" font-size="7" font-weight="bold" fill="var(--docsy-accent)" text-anchor="middle">
          已提取
        </text>
        <line
          x1="25"
          y1="45"
          x2="73"
          y2="45"
          stroke="var(--docsy-border-strong)"
          stroke-width="2.6"
          stroke-linecap="round"
        />
        <line
          x1="25"
          y1="56"
          x2="67"
          y2="56"
          stroke="var(--docsy-border-strong)"
          stroke-width="2.6"
          stroke-linecap="round"
        />
        <line
          x1="25"
          y1="67"
          x2="71"
          y2="67"
          stroke="var(--docsy-border-strong)"
          stroke-width="2.6"
          stroke-linecap="round"
        />
        <circle
          cx="66"
          cy="88"
          r="10"
          fill="var(--docsy-primary-soft)"
          stroke="var(--docsy-primary)"
          stroke-width="1.6"
        />
        <path
          class="svg-check-draw"
          pathLength="1"
          d="M 61.5 88 L 64.8 91.2 L 71 84.8"
          stroke="var(--docsy-primary)"
          stroke-width="2.2"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
      </svg>
    </template>

    <!-- ==================== PDF COMPRESS ==================== -->
    <template v-else-if="scene === 'pdf-compress'">
      <svg v-if="type === 'source'" viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <rect
          x="14"
          y="12"
          width="72"
          height="96"
          rx="6"
          fill="var(--docsy-surface-muted)"
          stroke="var(--docsy-border-strong)"
          stroke-width="2"
        />
        <g class="svg-vise-down">
          <path
            d="M 42 18 L 50 25 L 58 18"
            stroke="var(--docsy-accent)"
            stroke-width="2.2"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </g>
        <rect x="22" y="30" width="56" height="8" rx="2" fill="var(--docsy-border-strong)" />
        <rect x="22" y="42" width="56" height="8" rx="2" fill="var(--docsy-border-strong)" />
        <rect x="22" y="54" width="56" height="8" rx="2" fill="var(--docsy-border-strong)" />
        <g transform="translate(25, 72)">
          <rect width="50" height="20" rx="4" fill="var(--docsy-text-strong)" />
          <text
            x="25"
            y="13.5"
            font-size="8.5"
            font-weight="bold"
            fill="var(--docsy-surface-elevated)"
            text-anchor="middle"
          >
            原文件
          </text>
        </g>
        <g class="svg-vise-up">
          <path
            d="M 42 102 L 50 95 L 58 102"
            stroke="var(--docsy-accent)"
            stroke-width="2.2"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </g>
      </svg>
      <svg v-else viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <rect
          x="16"
          y="16"
          width="68"
          height="88"
          rx="6"
          fill="var(--docsy-surface-elevated)"
          stroke="var(--docsy-success)"
          stroke-width="2"
        />
        <line
          x1="26"
          y1="31"
          x2="68"
          y2="31"
          stroke="var(--docsy-primary-soft)"
          stroke-width="2.8"
          stroke-linecap="round"
        />
        <line
          x1="26"
          y1="41"
          x2="60"
          y2="41"
          stroke="var(--docsy-primary-soft)"
          stroke-width="2.8"
          stroke-linecap="round"
        />
        <line
          x1="26"
          y1="51"
          x2="72"
          y2="51"
          stroke="var(--docsy-primary-soft)"
          stroke-width="2.8"
          stroke-linecap="round"
        />
        <g class="svg-float-gentle" transform="translate(19, 68)">
          <rect width="62" height="24" rx="12" fill="var(--docsy-primary)" />
          <path d="M 12,12 L 18,5 L 17,11 L 22,11 L 14,19 L 15,13 Z" fill="var(--docsy-accent-light)" />
          <text
            x="39"
            y="15.5"
            font-size="9"
            font-weight="bold"
            fill="var(--docsy-surface-elevated)"
            text-anchor="middle"
          >
            轻量化
          </text>
        </g>
      </svg>
    </template>

    <!-- ==================== PDF ANTI-COPY ==================== -->
    <template v-else-if="scene === 'pdf-anticopy'">
      <svg v-if="type === 'source'" viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <rect
          x="14"
          y="12"
          width="72"
          height="96"
          rx="6"
          fill="var(--docsy-surface-elevated)"
          stroke="var(--docsy-border-strong)"
          stroke-width="2"
        />
        <rect class="svg-copy-sweep" x="22" y="32" width="54" height="12" rx="2" fill="var(--docsy-accent-soft)" />
        <line x1="24" y1="38" x2="72" y2="38" stroke="var(--docsy-accent)" stroke-width="2.5" stroke-linecap="round" />
        <line
          x1="24"
          y1="52"
          x2="64"
          y2="52"
          stroke="var(--docsy-border-strong)"
          stroke-width="2.5"
          stroke-linecap="round"
        />
        <line
          x1="24"
          y1="64"
          x2="56"
          y2="64"
          stroke="var(--docsy-border-strong)"
          stroke-width="2.5"
          stroke-linecap="round"
        />
        <path
          class="svg-float-gentle"
          d="M 68,40 L 78,50 L 73,51 L 76,57 L 73,58 L 70,52 L 66,54 Z"
          fill="var(--docsy-text-strong)"
          stroke="var(--docsy-surface-elevated)"
          stroke-width="1.2"
        />
      </svg>
      <svg v-else viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <rect
          x="14"
          y="12"
          width="72"
          height="96"
          rx="6"
          fill="var(--docsy-surface-elevated)"
          stroke="var(--docsy-primary)"
          stroke-width="2"
        />
        <text
          x="50"
          y="55"
          font-size="10"
          font-weight="bold"
          fill="var(--docsy-primary)"
          opacity="0.18"
          text-anchor="middle"
          transform="rotate(-30 50 55)"
        >
          DOCSY
        </text>
        <line
          x1="24"
          y1="32"
          x2="72"
          y2="32"
          stroke="var(--docsy-primary-soft)"
          stroke-width="2.5"
          stroke-linecap="round"
        />
        <line
          x1="24"
          y1="44"
          x2="64"
          y2="44"
          stroke="var(--docsy-primary-soft)"
          stroke-width="2.5"
          stroke-linecap="round"
        />
        <line
          x1="24"
          y1="56"
          x2="68"
          y2="56"
          stroke="var(--docsy-primary-soft)"
          stroke-width="2.5"
          stroke-linecap="round"
        />
        <g class="svg-float-gentle" transform="translate(30, 68)">
          <path d="M 20,2 L 34,6 V 16 C 34,26 20,32 20,32 C 20,32 6,26 6,16 V 6 Z" fill="var(--docsy-primary)" />
          <circle cx="20" cy="15" r="4.2" fill="var(--docsy-surface-elevated)" />
          <path d="M 20,13 V 17 M 18,15 H 22" stroke="var(--docsy-primary)" stroke-width="1.5" stroke-linecap="round" />
        </g>
      </svg>
    </template>

    <!-- ==================== PDF LONG SLICE ==================== -->
    <template v-else-if="scene === 'pdf-long-slice'">
      <svg v-if="type === 'source'" viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <rect
          x="28"
          y="6"
          width="44"
          height="108"
          rx="4"
          fill="var(--docsy-surface-elevated)"
          stroke="var(--docsy-border-strong)"
          stroke-width="1.8"
        />
        <line
          x1="34"
          y1="18"
          x2="66"
          y2="18"
          stroke="var(--docsy-border-strong)"
          stroke-width="2"
          stroke-linecap="round"
        />
        <line
          x1="34"
          y1="26"
          x2="58"
          y2="26"
          stroke="var(--docsy-border-strong)"
          stroke-width="2"
          stroke-linecap="round"
        />
        <g class="svg-cut-guide">
          <line
            x1="20"
            y1="42"
            x2="80"
            y2="42"
            stroke="var(--docsy-accent)"
            stroke-width="1.6"
            stroke-dasharray="3 2"
          />
          <circle cx="22" cy="42" r="2.4" fill="var(--docsy-accent)" />
        </g>
        <line
          x1="34"
          y1="52"
          x2="64"
          y2="52"
          stroke="var(--docsy-border-strong)"
          stroke-width="2"
          stroke-linecap="round"
        />
        <line
          x1="34"
          y1="60"
          x2="60"
          y2="60"
          stroke="var(--docsy-border-strong)"
          stroke-width="2"
          stroke-linecap="round"
        />
        <g class="svg-cut-guide svg-cut-guide--delay">
          <line
            x1="20"
            y1="78"
            x2="80"
            y2="78"
            stroke="var(--docsy-accent)"
            stroke-width="1.6"
            stroke-dasharray="3 2"
          />
          <circle cx="22" cy="78" r="2.4" fill="var(--docsy-accent)" />
        </g>
        <line
          x1="34"
          y1="88"
          x2="66"
          y2="88"
          stroke="var(--docsy-border-strong)"
          stroke-width="2"
          stroke-linecap="round"
        />
        <line
          x1="34"
          y1="96"
          x2="52"
          y2="96"
          stroke="var(--docsy-border-strong)"
          stroke-width="2"
          stroke-linecap="round"
        />
      </svg>
      <svg v-else viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <rect
          x="24"
          y="22"
          width="58"
          height="82"
          rx="4"
          fill="var(--docsy-surface-muted)"
          stroke="var(--docsy-border-strong)"
          stroke-width="1.5"
        />
        <g class="svg-float-gentle">
          <rect
            x="18"
            y="14"
            width="58"
            height="82"
            rx="4"
            fill="var(--docsy-surface-elevated)"
            stroke="var(--docsy-primary)"
            stroke-width="2"
          />
          <line x1="24" y1="22" x2="70" y2="22" stroke="var(--docsy-primary)" stroke-width="1.2" />
          <circle cx="26" cy="18" r="1.5" fill="var(--docsy-accent)" />
          <rect
            x="26"
            y="28"
            width="42"
            height="48"
            rx="3"
            fill="var(--docsy-primary-soft)"
            stroke="var(--docsy-border-strong)"
            stroke-width="1"
          />
          <line x1="30" y1="38" x2="62" y2="38" stroke="var(--docsy-primary)" stroke-width="2" stroke-linecap="round" />
          <line x1="30" y1="47" x2="56" y2="47" stroke="var(--docsy-primary)" stroke-width="2" stroke-linecap="round" />
          <line x1="30" y1="56" x2="64" y2="56" stroke="var(--docsy-primary)" stroke-width="2" stroke-linecap="round" />
          <line
            x1="42"
            y1="88"
            x2="52"
            y2="88"
            stroke="var(--docsy-text-muted)"
            stroke-width="1.5"
            stroke-linecap="round"
          />
        </g>
      </svg>
    </template>

    <!-- ==================== EVIDENCE ==================== -->
    <template v-else-if="scene === 'evidence'">
      <svg v-if="type === 'source'" viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <path
          d="M 12,24 C 12,20 15,16 19,16 H 42 L 50,24 H 83 C 87,24 90,27 90,31 V 98 C 90,102 87,106 83,106 H 19 C 15,106 12,102 12,98 Z"
          fill="var(--docsy-accent-soft)"
          stroke="var(--docsy-accent)"
          stroke-width="2"
        />
        <g class="svg-dossier-peek">
          <rect
            x="22"
            y="38"
            width="56"
            height="54"
            rx="4"
            fill="var(--docsy-surface-elevated)"
            stroke="var(--docsy-border-strong)"
            stroke-width="1.5"
          />
          <rect x="28" y="46" width="30" height="6" rx="2" fill="var(--docsy-accent)" />
          <line
            x1="28"
            y1="60"
            x2="68"
            y2="60"
            stroke="var(--docsy-border-strong)"
            stroke-width="2"
            stroke-linecap="round"
          />
          <line
            x1="28"
            y1="70"
            x2="62"
            y2="70"
            stroke="var(--docsy-border-strong)"
            stroke-width="2"
            stroke-linecap="round"
          />
          <line
            x1="28"
            y1="80"
            x2="54"
            y2="80"
            stroke="var(--docsy-border-strong)"
            stroke-width="2"
            stroke-linecap="round"
          />
        </g>
      </svg>
      <svg v-else viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <rect
          x="10"
          y="18"
          width="38"
          height="84"
          rx="3"
          fill="var(--docsy-surface-elevated)"
          stroke="var(--docsy-primary)"
          stroke-width="1.6"
        />
        <rect
          x="52"
          y="18"
          width="38"
          height="84"
          rx="3"
          fill="var(--docsy-surface-elevated)"
          stroke="var(--docsy-primary)"
          stroke-width="1.6"
        />
        <line
          x1="16"
          y1="30"
          x2="42"
          y2="30"
          stroke="var(--docsy-primary-soft)"
          stroke-width="2.4"
          stroke-linecap="round"
        />
        <line
          x1="16"
          y1="40"
          x2="40"
          y2="40"
          stroke="var(--docsy-primary-soft)"
          stroke-width="2.4"
          stroke-linecap="round"
        />
        <line
          x1="58"
          y1="30"
          x2="84"
          y2="30"
          stroke="var(--docsy-primary-soft)"
          stroke-width="2.4"
          stroke-linecap="round"
        />
        <line
          x1="58"
          y1="40"
          x2="80"
          y2="40"
          stroke="var(--docsy-primary-soft)"
          stroke-width="2.4"
          stroke-linecap="round"
        />
        <g class="svg-stamp-pulse">
          <circle
            cx="71"
            cy="74"
            r="13"
            stroke="var(--docsy-accent)"
            stroke-width="2"
            fill="var(--docsy-accent-soft)"
          />
          <circle
            cx="71"
            cy="74"
            r="9.8"
            stroke="var(--docsy-accent)"
            stroke-width="1"
            stroke-dasharray="2 2"
            fill="none"
          />
          <text x="71" y="77.5" font-size="7" font-weight="bold" fill="var(--docsy-accent)" text-anchor="middle">
            页段
          </text>
        </g>
        <rect x="14" y="86" width="30" height="10" rx="3" fill="var(--docsy-surface-muted)" />
        <text x="29" y="93.5" font-size="6" fill="var(--docsy-text-muted)" text-anchor="middle">P.001</text>
      </svg>
    </template>

    <!-- ==================== TEMPLATE ==================== -->
    <template v-else-if="scene === 'template'">
      <svg v-if="type === 'source'" viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <rect
          x="14"
          y="10"
          width="72"
          height="100"
          rx="6"
          fill="var(--docsy-surface-elevated)"
          stroke="var(--docsy-primary)"
          stroke-width="2"
        />
        <rect x="14" y="10" width="22" height="14" rx="2" fill="var(--docsy-primary)" />
        <text x="25" y="20" font-size="8" font-weight="bold" fill="var(--docsy-surface-elevated)" text-anchor="middle">
          W
        </text>
        <g class="svg-token-pulse">
          <rect
            x="24"
            y="36"
            width="48"
            height="12"
            rx="3"
            fill="var(--docsy-token-amber)"
            stroke="var(--docsy-token-amber-border)"
            stroke-width="1"
          />
          <text x="48" y="44.5" font-size="7" fill="var(--docsy-token-amber-text)" text-anchor="middle">{当事人}</text>
        </g>
        <line
          x1="24"
          y1="58"
          x2="74"
          y2="58"
          stroke="var(--docsy-border-strong)"
          stroke-width="2.5"
          stroke-linecap="round"
        />
        <g class="svg-token-pulse svg-token-pulse--delay">
          <rect
            x="24"
            y="68"
            width="44"
            height="12"
            rx="3"
            fill="var(--docsy-token-amber)"
            stroke="var(--docsy-token-amber-border)"
            stroke-width="1"
          />
          <text x="46" y="76.5" font-size="7" fill="var(--docsy-token-amber-text)" text-anchor="middle">{签约日}</text>
        </g>
        <line
          x1="24"
          y1="90"
          x2="64"
          y2="90"
          stroke="var(--docsy-border-strong)"
          stroke-width="2.5"
          stroke-linecap="round"
        />
      </svg>
      <svg v-else viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <rect
          x="14"
          y="10"
          width="72"
          height="100"
          rx="6"
          fill="var(--docsy-surface-elevated)"
          stroke="var(--docsy-primary)"
          stroke-width="2"
        />
        <rect x="14" y="10" width="22" height="14" rx="2" fill="var(--docsy-primary)" />
        <text x="25" y="20" font-size="8" font-weight="bold" fill="var(--docsy-surface-elevated)" text-anchor="middle">
          W
        </text>
        <text x="24" y="44" font-size="8" font-weight="bold" fill="var(--docsy-text-strong)">已填写文书</text>
        <line
          class="svg-ink-write"
          pathLength="1"
          x1="24"
          y1="56"
          x2="74"
          y2="56"
          stroke="var(--docsy-primary)"
          stroke-width="2.2"
          stroke-linecap="round"
        />
        <line
          class="svg-ink-write svg-ink-write--delay"
          pathLength="1"
          x1="24"
          y1="66"
          x2="68"
          y2="66"
          stroke="var(--docsy-border-strong)"
          stroke-width="2.2"
          stroke-linecap="round"
        />
        <text x="24" y="80" font-size="7.5" fill="var(--docsy-text-muted)">2026-10-20</text>
        <g class="svg-stamp-pulse">
          <circle
            cx="68"
            cy="84"
            r="12"
            stroke="var(--docsy-accent)"
            stroke-width="1.8"
            fill="var(--docsy-accent-soft)"
          />
          <text x="68" y="87.5" font-size="7" font-weight="bold" fill="var(--docsy-accent)" text-anchor="middle">
            已生成
          </text>
        </g>
      </svg>
    </template>

    <!-- ==================== IMAGE PADDLER ==================== -->
    <template v-else-if="scene === 'image-paddler'">
      <svg v-if="type === 'source'" viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <g class="svg-polaroid-left">
          <rect
            x="15"
            y="20"
            width="44"
            height="52"
            rx="4"
            fill="var(--docsy-surface-elevated)"
            stroke="var(--docsy-border-strong)"
            stroke-width="1.5"
          />
          <rect x="19" y="24" width="36" height="34" rx="2" fill="var(--docsy-primary-soft)" />
          <circle cx="37" cy="41" r="6" fill="var(--docsy-primary)" />
        </g>
        <g class="svg-polaroid-right">
          <rect
            x="38"
            y="40"
            width="46"
            height="54"
            rx="4"
            fill="var(--docsy-surface-elevated)"
            stroke="var(--docsy-border-strong)"
            stroke-width="1.5"
          />
          <rect x="42" y="44" width="38" height="36" rx="2" fill="var(--docsy-accent-soft)" />
          <path d="M 46,70 L 56,56 L 64,66 L 71,60 L 77,70 Z" fill="var(--docsy-accent)" />
        </g>
      </svg>
      <svg v-else viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <rect
          x="14"
          y="10"
          width="72"
          height="100"
          rx="6"
          fill="var(--docsy-surface-elevated)"
          stroke="var(--docsy-primary)"
          stroke-width="2"
        />
        <rect
          x="22"
          y="20"
          width="26"
          height="34"
          rx="2"
          fill="var(--docsy-primary-soft)"
          stroke="var(--docsy-primary)"
          stroke-width="1.2"
        />
        <rect
          x="52"
          y="20"
          width="26"
          height="34"
          rx="2"
          fill="var(--docsy-accent-soft)"
          stroke="var(--docsy-accent)"
          stroke-width="1.2"
        />
        <rect
          x="22"
          y="60"
          width="26"
          height="34"
          rx="2"
          fill="var(--docsy-accent-soft)"
          stroke="var(--docsy-accent)"
          stroke-width="1.2"
        />
        <rect
          x="52"
          y="60"
          width="26"
          height="34"
          rx="2"
          fill="var(--docsy-primary-soft)"
          stroke="var(--docsy-primary)"
          stroke-width="1.2"
        />
        <g class="sparkle-dot">
          <circle
            cx="50"
            cy="57"
            r="3.2"
            stroke="var(--docsy-primary)"
            stroke-width="1.2"
            fill="var(--docsy-surface-elevated)"
          />
          <circle cx="50" cy="57" r="1.2" fill="var(--docsy-accent)" />
        </g>
      </svg>
    </template>

    <!-- ==================== VIDEO EXTRACT ==================== -->
    <template v-else-if="scene === 'video-extract'">
      <svg v-if="type === 'source'" viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <rect x="20" y="10" width="60" height="100" rx="5" fill="var(--docsy-sidebar)" />
        <g class="svg-film-sprockets">
          <rect x="24" y="18" width="6" height="8" rx="1.5" fill="var(--docsy-surface-elevated)" />
          <rect x="24" y="34" width="6" height="8" rx="1.5" fill="var(--docsy-surface-elevated)" />
          <rect x="24" y="50" width="6" height="8" rx="1.5" fill="var(--docsy-surface-elevated)" />
          <rect x="24" y="66" width="6" height="8" rx="1.5" fill="var(--docsy-surface-elevated)" />
          <rect x="24" y="82" width="6" height="8" rx="1.5" fill="var(--docsy-surface-elevated)" />
          <rect x="24" y="98" width="6" height="8" rx="1.5" fill="var(--docsy-surface-elevated)" />
          <rect x="70" y="18" width="6" height="8" rx="1.5" fill="var(--docsy-surface-elevated)" />
          <rect x="70" y="34" width="6" height="8" rx="1.5" fill="var(--docsy-surface-elevated)" />
          <rect x="70" y="50" width="6" height="8" rx="1.5" fill="var(--docsy-surface-elevated)" />
          <rect x="70" y="66" width="6" height="8" rx="1.5" fill="var(--docsy-surface-elevated)" />
          <rect x="70" y="82" width="6" height="8" rx="1.5" fill="var(--docsy-surface-elevated)" />
          <rect x="70" y="98" width="6" height="8" rx="1.5" fill="var(--docsy-surface-elevated)" />
        </g>
        <rect x="34" y="24" width="32" height="26" rx="2" fill="var(--docsy-primary-hover)" />
        <polygon class="sparkle-dot" points="46,32 56,37 46,42" fill="var(--docsy-accent-light)" />
        <rect x="34" y="60" width="32" height="26" rx="2" fill="var(--docsy-primary-hover)" />
        <polygon points="46,68 56,73 46,78" fill="var(--docsy-surface-elevated)" opacity="0.8" />
      </svg>
      <svg v-else viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <g class="svg-float-gentle">
          <rect
            x="14"
            y="14"
            width="72"
            height="42"
            rx="4"
            fill="var(--docsy-surface-elevated)"
            stroke="var(--docsy-primary)"
            stroke-width="1.8"
          />
          <rect x="18" y="18" width="64" height="26" rx="2" fill="var(--docsy-primary-soft)" />
          <circle cx="50" cy="31" r="5" fill="var(--docsy-primary)" />
          <rect x="20" y="46.5" width="38" height="7" rx="2" fill="var(--docsy-primary)" />
          <text
            x="39"
            y="52"
            font-size="5.5"
            font-weight="bold"
            fill="var(--docsy-surface-elevated)"
            text-anchor="middle"
          >
            00:01:24
          </text>
        </g>
        <rect
          x="14"
          y="64"
          width="72"
          height="42"
          rx="4"
          fill="var(--docsy-surface-elevated)"
          stroke="var(--docsy-accent)"
          stroke-width="1.8"
        />
        <rect x="18" y="68" width="64" height="26" rx="2" fill="var(--docsy-accent-soft)" />
        <circle cx="50" cy="81" r="5" fill="var(--docsy-accent)" />
        <rect x="20" y="96.5" width="38" height="7" rx="2" fill="var(--docsy-accent)" />
        <text
          x="39"
          y="102"
          font-size="5.5"
          font-weight="bold"
          fill="var(--docsy-surface-elevated)"
          text-anchor="middle"
        >
          00:02:10
        </text>
      </svg>
    </template>

    <!-- ==================== GENERIC / FALLBACK ==================== -->
    <template v-else>
      <svg viewBox="0 0 100 120" class="illus-svg" fill="none" aria-hidden="true">
        <rect
          x="14"
          y="10"
          width="72"
          height="100"
          rx="6"
          fill="var(--docsy-surface-elevated)"
          stroke="var(--docsy-border-strong)"
          stroke-width="2"
        />
        <line x1="24" y1="32" x2="68" y2="32" stroke="var(--docsy-primary)" stroke-width="3" stroke-linecap="round" />
        <line
          x1="24"
          y1="46"
          x2="76"
          y2="46"
          stroke="var(--docsy-border-strong)"
          stroke-width="2.5"
          stroke-linecap="round"
        />
        <line
          x1="24"
          y1="58"
          x2="60"
          y2="58"
          stroke="var(--docsy-border-strong)"
          stroke-width="2.5"
          stroke-linecap="round"
        />
        <line
          x1="24"
          y1="70"
          x2="70"
          y2="70"
          stroke="var(--docsy-border-strong)"
          stroke-width="2.5"
          stroke-linecap="round"
        />
      </svg>
    </template>
    <SceneMotionAccent v-if="active || ambient" :scene="scene" :active="active" />
  </div>
</template>

<script setup>
import SceneMotionAccent from './SceneMotionAccent.vue'

defineProps({
  active: { type: Boolean, default: false },
  ambient: { type: Boolean, default: true },
  scene: { type: String, default: 'generic' },
  type: { type: String, default: 'source', validator: (v) => ['source', 'target'].includes(v) },
})
</script>

<style scoped>
.scene-illustration {
  position: relative;
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
}

.illus-svg {
  width: 100%;
  height: 100%;
  max-height: 108px;
  overflow: visible;
  filter: drop-shadow(0 2px 6px rgba(48, 41, 32, 0.06));
  transition: transform 0.3s var(--ease-out);
}

.scene-illustration:hover .illus-svg {
  transform: scale(1.03);
}

.svg-marquee-march {
  animation: svg-dash-march 2.4s linear infinite;
}

.svg-corners-breathe,
.svg-shackle-lift,
.svg-merge-sheet-a,
.svg-merge-sheet-b,
.svg-scissor-snip,
.svg-split-upper,
.svg-split-lower,
.svg-extract-lift,
.svg-vise-down,
.svg-vise-up,
.svg-stamp-pulse,
.svg-polaroid-left,
.svg-polaroid-right,
.svg-float-gentle,
.sparkle-dot {
  transform-box: fill-box;
  transform-origin: center;
}

.svg-corners-breathe {
  animation: svg-breathe-in 2.8s ease-in-out infinite;
}

.svg-check-draw {
  stroke-dasharray: 1;
  animation: svg-check-trace 3.2s ease-in-out infinite;
}

.svg-shackle-lift {
  animation: svg-shackle-pop 3s ease-in-out infinite;
}

.svg-merge-sheet-a {
  animation: svg-converge-a 3.2s ease-in-out infinite;
}

.svg-merge-sheet-b {
  animation: svg-converge-b 3.2s ease-in-out infinite;
}

.svg-spine-stitch {
  animation: svg-dash-march 2.8s linear infinite;
}

.svg-ribbon-sway {
  transform-box: fill-box;
  transform-origin: top center;
  animation: svg-ribbon-wave 3.4s ease-in-out infinite;
}

.svg-scissor-snip {
  animation: svg-scissor-slide 3s ease-in-out infinite;
}

.svg-split-upper {
  animation: svg-part-up 2.8s ease-in-out infinite;
}

.svg-split-lower {
  animation: svg-part-down 2.8s ease-in-out infinite;
}

.svg-extract-lift {
  animation: svg-lift-sheet 3s ease-in-out infinite;
}

.svg-vise-down {
  animation: svg-press-down 2.4s ease-in-out infinite;
}

.svg-vise-up {
  animation: svg-press-up 2.4s ease-in-out infinite;
}

.svg-copy-sweep {
  transform-box: fill-box;
  transform-origin: left center;
  animation: svg-highlight-sweep 3s ease-in-out infinite;
}

.svg-cut-guide {
  animation: svg-cut-glide 2.8s ease-in-out infinite;
}

.svg-cut-guide--delay {
  animation-delay: -1.4s;
}

.svg-dossier-peek {
  animation: svg-part-up 3.2s ease-in-out infinite;
}

.svg-stamp-pulse {
  animation: svg-stamp 3s ease-in-out infinite;
}

.svg-token-pulse {
  animation: svg-token-glow 2.8s ease-in-out infinite;
}

.svg-token-pulse--delay {
  animation-delay: -1.4s;
}

.svg-ink-write {
  stroke-dasharray: 1;
  animation: svg-check-trace 3s ease-in-out infinite;
}

.svg-ink-write--delay {
  animation-delay: -0.9s;
}

.svg-polaroid-left {
  animation: svg-rock-left 3.4s ease-in-out infinite;
}

.svg-polaroid-right {
  animation: svg-rock-right 3.6s ease-in-out infinite;
}

.svg-film-sprockets {
  animation: svg-film-scroll 2.6s linear infinite;
}

.svg-float-gentle {
  animation: svg-bob 3s ease-in-out infinite;
}

.sparkle-dot {
  animation: pulse-sparkle 2s ease-in-out infinite alternate;
}

.sparkle-dot--delay {
  animation-delay: -1s;
}

.scene-illustration.is-active .svg-marquee-march,
.scene-illustration.is-active .svg-corners-breathe,
.scene-illustration.is-active .svg-shackle-lift,
.scene-illustration.is-active .svg-scissor-snip,
.scene-illustration.is-active .svg-extract-lift,
.scene-illustration.is-active .svg-vise-down,
.scene-illustration.is-active .svg-vise-up,
.scene-illustration.is-active .svg-film-sprockets {
  animation-duration: 1.4s;
}

@keyframes svg-dash-march {
  to {
    stroke-dashoffset: -14;
  }
}

@keyframes svg-breathe-in {
  0%,
  100% {
    transform: scale(1.03);
  }
  50% {
    transform: scale(0.95);
  }
}

@keyframes svg-check-trace {
  0%,
  10% {
    stroke-dashoffset: 1;
    opacity: 0.3;
  }
  45%,
  85% {
    stroke-dashoffset: 0;
    opacity: 1;
  }
  100% {
    stroke-dashoffset: 0;
    opacity: 0.4;
  }
}

@keyframes svg-shackle-pop {
  0%,
  100% {
    transform: translateY(0) rotate(0deg);
  }
  45%,
  65% {
    transform: translateY(-3px) rotate(-10deg);
  }
}

@keyframes svg-converge-a {
  0%,
  100% {
    transform: translate(0, 0);
  }
  50% {
    transform: translate(3px, -2px);
  }
}

@keyframes svg-converge-b {
  0%,
  100% {
    transform: translate(0, 0);
  }
  50% {
    transform: translate(-3px, 1px);
  }
}

@keyframes svg-ribbon-wave {
  0%,
  100% {
    transform: scaleY(1) skewX(0deg);
  }
  50% {
    transform: scaleY(1.06) skewX(-2deg);
  }
}

@keyframes svg-scissor-slide {
  0%,
  100% {
    transform: translate(0, 0) rotate(0deg);
  }
  50% {
    transform: translate(-8px, 0) rotate(-6deg);
  }
}

@keyframes svg-part-up {
  0%,
  100% {
    transform: translateY(0);
  }
  50% {
    transform: translateY(-2.5px);
  }
}

@keyframes svg-part-down {
  0%,
  100% {
    transform: translateY(0);
  }
  50% {
    transform: translateY(2.5px);
  }
}

@keyframes svg-lift-sheet {
  0%,
  100% {
    transform: translate(0, 0);
  }
  50% {
    transform: translate(3px, -4px);
  }
}

@keyframes svg-press-down {
  0%,
  100% {
    transform: translateY(-2px);
  }
  50% {
    transform: translateY(2px);
  }
}

@keyframes svg-press-up {
  0%,
  100% {
    transform: translateY(2px);
  }
  50% {
    transform: translateY(-2px);
  }
}

@keyframes svg-highlight-sweep {
  0%,
  100% {
    transform: scaleX(0.35);
    opacity: 0.45;
  }
  50%,
  75% {
    transform: scaleX(1);
    opacity: 0.9;
  }
}

@keyframes svg-cut-glide {
  0%,
  100% {
    opacity: 0.5;
  }
  50% {
    opacity: 1;
  }
}

@keyframes svg-stamp {
  0%,
  100% {
    transform: scale(1) rotate(-4deg);
  }
  50% {
    transform: scale(1.07) rotate(2deg);
  }
}

@keyframes svg-token-glow {
  0%,
  100% {
    opacity: 0.78;
    transform: translateY(0);
  }
  50% {
    opacity: 1;
    transform: translateY(-1.5px);
  }
}

@keyframes svg-rock-left {
  0%,
  100% {
    transform: rotate(-10deg) translateY(0);
  }
  50% {
    transform: rotate(-6deg) translateY(-2px);
  }
}

@keyframes svg-rock-right {
  0%,
  100% {
    transform: rotate(8deg) translateY(0);
  }
  50% {
    transform: rotate(4deg) translateY(-2px);
  }
}

@keyframes svg-film-scroll {
  0% {
    transform: translateY(0);
  }
  100% {
    transform: translateY(-8px);
  }
}

@keyframes svg-bob {
  0%,
  100% {
    transform: translateY(0);
  }
  50% {
    transform: translateY(-2.5px);
  }
}

@keyframes pulse-sparkle {
  0% {
    transform: scale(0.85);
    opacity: 0.55;
  }
  100% {
    transform: scale(1.25);
    opacity: 1;
  }
}

@media (prefers-reduced-motion: reduce) {
  .scene-illustration * {
    animation: none !important;
    transition: none !important;
  }
}
</style>
