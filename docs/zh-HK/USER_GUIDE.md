# OpenHelm — 使用手冊

**語言：** [English](../user-guide/USER_GUIDE.md) | 繁體中文（香港）

> 本手冊每一張截圖都係 OpenHelm 真實畫面，擷取自內置示範資料（*Apollo Platform Modernisation* —— 3 個專案、
> 31 個工作包、2 個看板、4 個 Wiki 頁、6 條工時記錄）。截圖有英文與 繁體中文（香港）兩套；頂欄嘅語言切換會一次過改整個介面。

---

## 目錄

1. OpenHelm 係咩
2. 登入
3. 介面導覽
4. My Page —— 你嘅每日儀表板
5. 專案
6. 工作包
7. 狀態關卡審批
8. Gantt 圖
9. 看板
10. 待辦清單與 Sprint
11. 行事曆與團隊規劃
12. Wiki
13. 工時與成本
14. 通知
15. 帳號與安全
16. 專案設定
17. 管理（Administration）
18. 角色與權限
19. 由舊系統遷移資料
20. 範圍界線 —— OpenHelm 刻意唔做嘅事
21. 常見問題與排錯
22. 深入閱讀
23. 呢啲截圖係點樣產生

---

## 1. OpenHelm 係咩

OpenHelm 係一個自架（self-hosted）專案管理平台：**Rust** workspace（`openhelm-server`、`openhelm-migrate`、
`openhelm-db`、`openhelm-auth`、`openhelm-core`）、**PostgreSQL 17+**，加上 **Angular 22** 前端。它以單一自包含
binary 或者一個 `< 80 MB` 嘅 Docker image 交付，介面係雙語（English / 繁體中文（香港）），一按即切。

每個專案有八個模組，可各自開關（專案設定 → 模組）：

| 模組 | 你得到咩 |
|---|---|
| 工作包 | 核心追蹤器：類型、狀態、優先級、階層、過濾、匯出 |
| Gantt 圖 | 時間軸（可拖拉改期／改工期）、相依箭咀、指定時點基線比較、PDF 匯出 |
| 看板 | 七種分組模式嘅 Kanban、WIP 上限、拖拉操作 |
| 待辦清單 | Sprint 規劃：分組桶、故事點數、多個同時進行嘅 Sprint、燃盡圖 |
| 行事曆 | 按開始／到期日期將工作包放上月份格 |
| 團隊規劃 | 逐人逐週睇邊個做緊咩 |
| Wiki | GFM 頁面、修訂與差異比較、附件、`#1234` 引用 |
| 工時與成本 | 工時與成本記錄、時薪率、報表與 CSV／XLSX 匯出 |

所有資料都以組織（`org_id`）分隔，所以一套部署可以服務多個租戶，而專案、使用者與審批鏈各自獨立。

---

## 2. 登入

![登入畫面](../user-guide/images/zh-HK/01-login.jpg)

1. 打開部署網址（例如 `https://pm.example.com`）。
2. 輸入 **login** 同 **password**，按 **Sign in**。
3. 如果帳號已啟用 TOTP 兩步驗證，同一表單會要求你輸入 6 位數驗證碼。

**單一登入。** 管理員設定好身份供應商之後，本地登入表單下面會多出按鈕（OIDC／OAuth 2.0、SAML 2.0）。兩條路最終
都係同一個 session；目錄只用嚟**認證**，同埋啟用／停用帳號。

**第一次啟動。** 全新安裝會建立一個管理員帳號（`admin`），密碼來自 `OPENHELM_ADMIN_PASSWORD`（預設值見
`docs/INSTALL.md`）。請即刻改密碼（*My Account → 改密碼*），再啟用 2FA。

**Session 過期？** Session 用 JWT，會過期（`OPENHELM_JWT_TTL_SECS`）。Token 一過期就會被送回登入畫面；表單內容
唔會保留，所以長時間編輯之前要先完成。

---

## 3. 介面導覽

![My Page](../user-guide/images/zh-HK/02-my-page.jpg)

**頂欄**

| 元件 | 功能 |
|---|---|
| ☰ | 收合／展開左側欄 |
| OpenHelm 標誌 | 返回 My Page |
| **Select a project** 專案選擇器 | 直接跳去某專案嘅 Overview；列出你係成員嘅所有專案 |
| 搜尋框（`Search #id or subject…`） | 全域工作包搜尋 —— 打 `#1234` 精確命中，或者打主旨內任何字 |
| **+** | 就地快速建立工作包，唔用離開當前頁面 |
| 🔔 鈴鐺（連數字） | 通知；按一下開通知清單 |
| **English / 繁體中文** | 語言切換。選擇會存落你嘅帳號，所有裝置都生效 |
| 頭像／登入名 | 登出、去 My Page 或 Account & Security |

**左側欄 —— 工作區層級**（未揀專案時）

*My Page · Projects · Work Packages · Gantt Chart · Boards · Calendar · Team Planner · Time & Costs ·
Notifications · Administration*

**左側欄 —— 專案層級**

*Overview · Work Packages · Gantt Chart · Boards · Backlogs · Calendar · Team Planner · Wiki · Time & Costs ·
Project Settings*，最上面有 **← Back to Workspace**。只會顯示該專案已啟用嘅模組。

**全域工作區。** *Work Packages*、*Gantt Chart*、*Boards*、*Calendar*、*Team Planner*、*Time & Costs* 亦有工作區
層級版本 —— 同一啲檢視但跨所有你睇得到嘅專案，方便答「我喺所有專案有咩要做」。

---

## 4. My Page —— 你嘅每日儀表板

![My Page 與待我審批](../user-guide/images/zh-HK/02-my-page.jpg)

My Page 係登入後首頁，同時係你嘅審批收件箱。

| 小工具 | 內容 |
|---|---|
| **Pending My Approval** | 每一個等你決定嘅工作包，連關卡名、轉換（`In progress → Closed`），並有就地嘅 **原因／備註** 欄位同 **Approve**、**Reject** 按鈕 |
| **My Work Packages** | 指派畀你、或者你負責嘅工作包 |
| **Recent Notifications** | 最新通知行，另有 *View all notifications* 連結 |

* **Approve** 會推進審批鏈；如果關卡有第二級，工作包會轉去嗰位審批人，並由你清單消失。
* **Reject** 必須填原因。原因會寫入日誌，工作包回到關卡設定嘅「退回去邊個狀態」，作者會收到通知。
* **Customize** 打開儀表板格狀編輯器：揀欄數、行數同小工具擺位。版面按使用者儲存（專案 Overview 就按專案）。

上司角度見到同一個頁面（佢下屬提交咗工作包之後）：

![上司角度嘅 My Page](../user-guide/images/zh-HK/43-maya-my-page.jpg)

> 當工作包未輪到你嗰級，項目唔會顯示 **Approve** 按鈕；如果原本審批人休假並已授權代批，項目會標明代批。

---

## 5. 專案

### 5.1 專案清單

![專案清單](../user-guide/images/zh-HK/05-projects.jpg)

*Projects* 列出你係成員嘅所有專案，包括識別碼、名稱、狀態同模組標籤。**New project** 會要你填名稱、識別碼
（細寫、用減號，會出現在網址，例如 `/projects/apollo-platform/overview`）、描述同要啟用嘅模組。

### 5.2 專案概覽

![專案概覽](../user-guide/images/zh-HK/06-project-overview.jpg)

Overview 係專案首頁：描述、子專案、已啟用模組清單、專案狀態（public／private），同一個
**Work Packages Overview** 小工具顯示開啟同已結案工作包數目。

* **Customize** 重新排列所有開啟此專案嘅人都見到嘅小工具。
* 頁頭有 **Work Packages** 同 **Project Settings** 快捷鍵。
* 子專案列在 **SUBPROJECTS** 之下；子專案唔會自動繼承 —— 成員、模組、看板都係逐個專案設定。

---

## 6. 工作包

### 6.1 清單

![工作包清單](../user-guide/images/zh-HK/07-work-packages.jpg)

工具列由左至右：

| 控制項 | 備註 |
|---|---|
| **Filter by #id or text (Enter)…** | 自由文字、`#1234` 精確命中，或已儲存查詢 |
| **Filters** | 結構化條件：類型、狀態、優先級、負責人、日期、版本、自訂欄位 |
| 分組下拉（`(None)`） | 按狀態、負責人、版本、優先級、類型或自訂欄位分組 |
| **Hierarchy** 勾選 | 顯示父子階層樹，可展開／收合 |
| **Show sums** | 加一行總計：預估工時、故事點數、進度 |
| **Export CSV**／**Export Excel (XLSX)** | 匯出你眼前嘅行與欄 |
| **Saved Queries**／**Save Query** | 儲存現時嘅過濾、排序、欄位組合（亦可分享） |
| **+ Create** | 在此專案新增工作包 |

行內操作：

* **Status**、**Priority**、**Assignee** 係行內下拉。改完即刻儲存、寫入日誌，狀態更改仲會按工作流程矩陣與
  狀態關卡驗證。
* 按主旨或 `#ID` 連結，會打開分欄詳情面板。
* 右上角計數（`26 / 26`）表示符合行數對總數。

### 6.2 詳情面板 —— 六個頁籤

![工作包詳情 —— 概覽](../user-guide/images/zh-HK/08-wp-detail-overview.jpg)

揀一行會開分欄畫面：清單留左邊，工作包開右邊。標題列顯示 `#ID`、類型、專案、可編輯主旨同狀態下拉。

| 頁籤 | 內容 |
|---|---|
| **Overview** | 類型、優先級、負責人、負責人（responsible）、版本、分類、日期、預估／剩餘工時、完成百分比、故事點數、父項、手動排程、描述（GFM） |
| **Activity** | 日誌：欄位變更、留言、審批同埋係邊個做，依時序 |
| **Relations** | 阻擋／被封鎖、前置、後續、相關、重複 —— 連延遲天數 |
| **Watchers** | 邊個會收到通知；可加可減 |
| **Files** | 附件，連大小、類型、SHA-256 摘要同下載連結 |
| **Approvals** | 該工作包嘅審批鏈：關卡、級別、審批人、決定、原因、時間 |

活動紀錄：

![Activity 頁籤](../user-guide/images/zh-HK/09-wp-detail-activity.jpg)

關聯：

![Relations 頁籤](../user-guide/images/zh-HK/10-wp-detail-relations.jpg)

關注者：

![Watchers 頁籤](../user-guide/images/zh-HK/11-wp-detail-watchers.jpg)

附件：

![Files 頁籤](../user-guide/images/zh-HK/12-wp-detail-files.jpg)

審批：

![Approvals 頁籤](../user-guide/images/zh-HK/13-wp-detail-approvals.jpg)

### 6.3 描述、引用與附件

* 描述與留言係 **GFM Markdown**：標題、清單、表格、程式碼區塊、工作清單。
* 在描述、留言或 Wiki 寫 `#1234` 會連去該工作包；Wiki 渲染器會解析引用（resolve-macros），所以改專案名都唔
  會斷鏈。
* 附件可以掛在工作包與 Wiki 頁。摘要為 SHA-256，檔案寫入 `OPENHELM_FILES_DIR`（預設 `./files`）—— 請與
  PostgreSQL 一齊備份。
* 附件大小上限由 `OPENHELM_MAX_ATTACHMENT_BYTES` 控制（預設 50 MiB）。

---

## 7. 狀態關卡審批

呢個係 OpenHelm 同一般追蹤器最唔同嘅地方：**結案可以要求具名審批**，而審批人係由組織架構推導，唔係硬編碼角色。

### 7.1 關卡點樣定義（管理員）

*Administration → Workflows & Status Gates* 有兩個頁籤：

* **Transition Matrix** —— 揀工作包類型同角色，勾選允許嘅「狀態 → 狀態」轉換。`Asg`（只限負責人）同
  `Aut`（只限作者）可進一步收窄。
* **Status Gate Approval Designer** —— 揀類型同轉換（例如 Task：*In progress → Closed*），定義一或多級次序，
  以及被退回時回到邊個狀態。

每級可選嘅審批人類型：

| 審批人類型 | 解析為 |
|---|---|
| `submitter_supervisor` | 提交審批嗰位嘅直屬上司（來自 *Org Memberships*） |
| `assignee_supervisor` | 負責人嘅直屬上司 |
| `project_supervisor` | 專案層級上司覆寫；冇就用組織直屬上司 |
| `project_role` | 持有指定專案角色嘅所有人（例如 *Project admin*） |
| `specific_user` | 指定某一個人 |

### 7.2 提交、批准、退回

1. 作者將工作包狀態改為 **Pending approval**（或者改做設咗關卡嘅轉換）。
2. OpenHelm 建立審批請求並通知第一級審批人。工作包在所有清單、看板、Gantt 都顯示 *Pending approval*。
3. 審批人去 **My Page**（或 **Approvals** 頁籤）揀 **Approve** 或 **Reject**。
   * 批准多級關卡會推進到下一級；最後一級批准就套用目標狀態。
   * 退回**必須填原因**；原因寫入日誌，工作包退回關卡設定嘅「reject to」狀態（通常係 *Rejected*）。
4. 每個決定都係 append-only：審批鏈永遠唔會被改寫，相關日誌行都帶住操作者、時間同原因。

### 7.3 代批（休假授權）

*Administration → Approval Delegations* 讓審批人把審批職責在指定日期範圍內授權畀另一人（例如年尾休假）。生效期間：

* 代批人會在 **My Page** 見到該待審項目，
* 項目會標明代批，日誌同時記錄代批人同原本審批人。

![審批代批設定](../user-guide/images/zh-HK/32-admin-approval-delegations.jpg)

---

## 8. Gantt 圖

![Gantt 圖](../user-guide/images/zh-HK/14-gantt.jpg)

| 控制項 | 備註 |
|---|---|
| **Day / Week / Month / Quarter** | 時間軸縮放 |
| **Today** | 捲到今日（紅線） |
| **Fit** | 將時間軸縮放到眼前工作包 |
| **Search** | 按主旨過濾行 |
| **Baseline Comparison** | 疊加已儲存基線同現時計劃 |
| **Export PDF** | 將當前檢視匯出向量 PDF，內嵌 CJK 字型子集 |
| **+ New Work Package** | 直接在圖上建立 |

* 行跟工作包階層（父項在子項上面）。
* **Precedes／follows** 關聯會畫相依箭咀，並遵守延遲天數。
* 每行顯示排程模式（`Manual` 表示日期被釘住，否則由子項與關聯推導）、開始、到期、工期日數。
* 圖中長條係 Epic；`#4` 與 `#5` 之間嘅箭咀來自 Relations 頁籤上設定嘅 *precedes* 關聯。

工作區層級亦有同一個圖（左側欄 *Gantt Chart*），跨所有你睇得到嘅專案。

---

## 9. 看板

![看板清單](../user-guide/images/zh-HK/15-boards.jpg)

看板屬於專案；清單顯示看板名、**模式**同卡片數。

![狀態看板](../user-guide/images/zh-HK/16-board-status.jpg)

### 9.1 七種看板模式

| 模式 | 欄位嚟自 | 卡片幾時出現 |
|---|---|---|
| **Free** | 你手動建立欄位 | 你手動加卡 |
| **Status** | 每個工作包狀態一欄 | 工作包狀態符合該欄 |
| **Assignee** | 每個負責人一欄 | 指派畀該人 |
| **Version** | 每個版本一欄 | 目標版本符合 |
| **Subproject** | 每個子專案一欄 | 屬於該子專案 |
| **Parent–child** | 每個父工作包一欄 | 係該父項嘅子項 |
| **Custom field** | 每個自訂欄位值一欄 | 欄位值符合 |

狀態／負責人／版本／子專案／父子／自訂欄位看板係**推導**出嚟：把卡由一欄拖去另一欄，會改到底層欄位（狀態、
負責人、版本…）並寫日誌，所以看板同清單永遠唔會唔一致。

### 9.2 有 WIP 上限嘅 Kanban

![有 WIP 上限嘅 Kanban](../user-guide/images/zh-HK/17-board-kanban-wip.jpg)

*Free* 看板係手動 Kanban：欄位有名、顏色同可選嘅 **WIP 上限**。欄頭顯示卡片數對上限，爆棚一眼睇到。把卡拖去
另一欄就移動；欄內位置會保留。

* **Filter cards by #id or subject** 可以在唔改底層工作包嘅情況下收窄繁忙看板。
* **+ New Work Package** 即場建立卡片。

---

## 10. 待辦清單與 Sprint

![待辦清單與燃盡圖](../user-guide/images/zh-HK/18-backlogs.jpg)

* **Burndown Chart** —— 所選 Sprint 嘅起始、已完成、剩餘故事點數，連指引線同預測。用右上角下拉切換 Sprint。
* **Active Sprints** —— 每個進行中嘅 Sprint（日期範圍、目標、點數、有序工作包清單）。可拖拉排序、行內改故事
  點數，或按 **Complete Sprint** 結算並移動未完成項目。
* **+ New Sprint** 建立下一個 Sprint（名稱、目標、日期範圍）。Sprint 先係 *planned*，之後才啟動 —— 可以同時
  多個 Sprint 進行中。
* **待辦分組桶** 將未排期項目分組（例如 *Quick wins*、*Platform hardening*），令待辦清單保持可讀。
* **+ New Work Package** 直接在待辦清單建立項目。

---

## 11. 行事曆與團隊規劃

![行事曆](../user-guide/images/zh-HK/19-calendar.jpg)

**行事曆** 按開始／到期日期將工作包放上月份格 —— 方便睇重疊同假期週（非工作日由管理員在 *Working Days &
Holidays* 設定）。

![團隊規劃](../user-guide/images/zh-HK/20-team-planner.jpg)

**團隊規劃** 每個人一行，顯示逐週被指派嘅工作，令你可以在 Sprint 開始前先平衡負載。

---

## 12. Wiki

![Wiki 頁面清單](../user-guide/images/zh-HK/21-wiki.jpg)

每個專案有自己嘅 Wiki。頁面係 GFM Markdown，並有以下功能：

* **修訂** —— 每次儲存都建立一個修訂（連修訂說明），任何兩個修訂都可以比較（差異由 API 提供，介面內渲染）。
* **附件** —— Wiki 頁嘅附件，同工作包附件一樣用 SHA-256 摘要與相同儲存規則。
* **`#1234` 引用** —— 連去工作包，改名都唔會斷。
* **頁面樹** —— 頁面可以有父頁同側欄次序位置。

![Wiki 修訂歷史與差異比較](../user-guide/images/zh-HK/22-wiki-page.jpg)

---

## 13. 工時與成本

![工時與成本](../user-guide/images/zh-HK/23-time-costs.jpg)

三個頁籤：**Log & Entries**、**Report**、**Rates & Cost Types**。

**Log Time** —— 揀工種（例如 *Development*）、工作包、日期、小時數，加備註，再按 **Log Time**。
**Start Timer** 開始一個計時中嘅記錄，之後可以在同一行停止。

**Log Cost** —— 按成本類型記錄成本行，連數量、日期同可選嘅覆寫成本。

**Recent Time Entries** 列出已記錄項目（使用者、時數、成本），每行有 **Delete**。時數與成本會累計到工作包
嘅 *spent time* 同專案報表。

* **Report** 按工種、使用者、工作包或成本類型，在日期範圍內彙總。
* **Rates & Cost Types**（專案設定／管理）定義每位使用者或每個成本類型嘅時薪率；系統會用 spent-on 日期當日
  生效嘅費率定價。
* **Export CSV** 與 **Export Excel (XLSX)** 按你過濾嘅內容匯出報表。

---

## 14. 通知

![通知](../user-guide/images/zh-HK/03-notifications.jpg)

頂欄鈴鐺顯示未讀通知；**Notifications** 頁列出全部，並有 *mark all as read*。以下情況會產生通知：被指派工作包、
被關注、被提及、加入審批級別、審批被請求／批准／退回，或者因為代批而成為代理審批人。按通知即開該工作包。

---

## 15. 帳號與安全

![帳號與安全](../user-guide/images/zh-HK/04-my-account.jpg)

* **Profile Summary** —— login、email、顯示名、組織資料。
* **Two-Factor Authentication (TOTP)** —— *Enable 2FA* 顯示 QR code／密鑰，要求輸入第一個驗證碼，並發出復原碼。
  管理員可以要求所有帳號啟用。
* **Personal Access Tokens (PAT)** —— 建立 token 時要填名稱、scopes（預設 `api`）同可選到期日。Token 值只會顯示
  一次。要用 REST API 寫腳本或接 CI，就用 PAT。
* **語言** —— 在頂欄切換 English 與 繁體中文（香港）；設定跟隨帳號。
* **密碼** —— 同一頁可以改密碼。改密碼唔會即刻踢走其他 session，如懷疑洩漏請輪換 token。

完整 REST 介面由運行中嘅伺服器自我描述：`GET /api-docs/openapi.json` 同 `/api-docs`。

---

## 16. 專案設定

每個專案有自己嘅設定，可在左側欄齒輪圖示進入。

![專案設定 —— 一般](../user-guide/images/zh-HK/24-settings-general.jpg)

| 頁籤 | 你設定咩 |
|---|---|
| **General** | 名稱、識別碼、描述、是否啟用、是否公開、狀態碼與說明 |
| **Modules** | 此專案啟用八個模組中邊幾個 |
| **Members** | 邊個係成員、用邊個專案角色（Project admin／Member／Reader） |
| **Supervisors** | 專案層級上司覆寫 —— 當組織直屬上司唔係合適人選時，指明本專案由誰審批 |
| **Versions** | 版本／發行，連開始與生效日期、狀態、可選 Wiki 頁；版本驅動 Gantt／看板過濾 |
| **Categories** | 用作分類工作包嘅分類 |
| **Activities** | 本專案可用嘅工時工種 |

![專案設定 —— 模組](../user-guide/images/zh-HK/25-settings-modules.jpg)

![專案設定 —— 成員](../user-guide/images/zh-HK/26-settings-members.jpg)

![專案設定 —— 上司覆寫](../user-guide/images/zh-HK/27-settings-supervisors.jpg)

![專案設定 —— 版本](../user-guide/images/zh-HK/28-settings-versions.jpg)

---

## 17. 管理（Administration）

*Administration* 只有管理員見到。左側欄分組如下：

| 分組 | 頁面 | 用途 |
|---|---|---|
| 使用者與權限 | **Users** | 建立、修改、停用使用者；重設密碼；設定帳號語言 |
| | **Groups** | 有成員嘅具名群組 —— 一次過指派去多個專案嘅單位 |
| | **Roles & Permissions** | 五個內建角色同各自帶咩權限位 |
| 組織與審批 | **Org Memberships** | 組織架構：部門、職位、員工編號同**直屬上司**（審批關卡就係解析佢）。支援 CSV 匯入 |
| | **Approval Delegations** | 審批人臨時休假授權（授權人 → 代批人、日期範圍、原因） |
| 工作包 | **Types** | Task、Milestone、Phase、Feature、Epic、Bug 同自訂類型；顏色與預設 |
| | **Statuses** | 狀態清單，連預設、已結案、唯讀旗標 |
| | **Priorities** | 優先級清單與顏色 |
| | **Custom Fields** | 以 JSONB 儲存嘅自訂欄位：文字、清單、整數、布林、日期、使用者、版本；可按專案套用 |
| | **Custom Actions** | 工作包上可重用嘅按鈕動作 |
| | **Workflows & Status Gates** | 逐類型＋角色嘅轉換矩陣，同狀態關卡審批設計器 |
| | **Working Days & Holidays** | 每週工作日、非工作日與假期；工期與 Gantt 計算會用 |
| 認證 | **Auth Providers** | OIDC／OAuth 2.0 用戶端、LDAP/AD 目錄、SAML 2.0 身份供應商、SCIM 2.0 帳號佈建用戶端 |

![管理 —— 使用者](../user-guide/images/zh-HK/29-admin-users.jpg)

![管理 —— 組織成員關係](../user-guide/images/zh-HK/30-admin-org-memberships.jpg)

![管理 —— 群組](../user-guide/images/zh-HK/31-admin-groups.jpg)

![管理 —— 工作流程與狀態關卡](../user-guide/images/zh-HK/33-admin-workflows.jpg)

![管理 —— 認證供應商](../user-guide/images/zh-HK/34-admin-auth-providers.jpg)

![管理 —— 自訂欄位](../user-guide/images/zh-HK/35-admin-custom-fields.jpg)

![管理 —— 工作日與假期](../user-guide/images/zh-HK/36-admin-working-days.jpg)

**值得記住嘅治理原則：** 身份供應商（OIDC、LDAP、SAML、SCIM）只做認證同帳號啟用／停用，永遠唔會碰
**Groups**、**Org Memberships**、**直屬上司**或**專案角色** —— 所以目錄同步改唔到你嘅審批鏈。

---

## 18. 角色與權限

| 角色 | 典型用途 |
|---|---|
| **Project admin** | 管理專案：設定、模組、成員、版本、看板、Wiki |
| **Member** | 建立與修改工作包、記錄工時、留言、編輯 Wiki 頁 |
| **Reader** | 只讀：工作包、Wiki、看板 |
| **Non-member** | 非成員嘅後備角色（通常冇權限） |
| **Anonymous** | 只用於公開專案（*public* 旗標） |

權限逐個請求按角色權限位檢查，再加工作流程轉換矩陣同（已啟用嘅）狀態關卡。見唔到某個按鈕，通常係角色冇權限、
該模組未啟用，或者你嘅角色唔准做嗰個轉換。

---

## 19. 由舊系統遷移資料

`openhelm-migrate` 係獨立 CLI，讀舊 PostgreSQL 資料庫同 `files/` 目錄，寫入 OpenHelm，保留工作包 ID、日誌
歷史、附件（SHA-256 核對）同 bcrypt 密碼雜湊。支援 `--dry-run` 同 JSON 報告，並刻意略過範圍外嘅資料表。

操作手冊（旗標、dry-run 輸出、sequence 校正、驗證清單）見 [docs/MIGRATION.md](../MIGRATION.md)。本手冊嘅截圖同
例子嚟自示範資料，唔會碰到真實遷移。

---

## 20. 範圍界線 —— OpenHelm 刻意唔做嘅事

九個相鄰功能**刻意唔做**（相關路由回 404）：

會議 · 新聞 · 討論區 · 文件管理 · 預算 · 外部雲端儲存整合 · GitHub/GitLab Pull Request · BIM · SVN/Git 瀏覽

如果你需要其中一項，答案係「唔喺呢度」—— 唔係「將來或者會做」。

---

## 21. 常見問題與排錯

**我見唔到某個專案。** 你唔係成員。請專案管理員在 *Project Settings → Members* 加你，或者請佢加你入群組。

**狀態下拉灰咗或者冇某個選項。** 工作流程矩陣唔准你嗰個角色做嗰個轉換（或者狀態係唯讀）。

**我改咗做 Pending approval 但冇反應。** 該轉換嘅關卡解析唔到審批人 —— 通常係提交者在 *Org Memberships* 冇設定
直屬上司。請管理員補齊組織架構，或者加一個代批。

**工作包係待審，但 My Page 冇 Approve。** 你唔係當前級別嘅審批人，或者該級解析到一個你冇嘅專案上司覆寫。

**Gantt 有行顯示 "Manual"。** 日期被手動釘住（`schedule_manually`）。清除它，日期就會由子項與關聯推導。

**大量修改之後數字唔對。** 重新載入檢視 —— 清單、看板、Gantt 讀同一份資料，但各自持有快照直到重新整理或過濾。

**切換語言後有啲位冇變。** 切換器將語言存落帳號；另一個 tab 已載入嘅頁面要重新載入才會跟。

**截圖入面係示範專案。** Apollo Platform Modernisation 資料集由文件／截圖 seed 腳本建立，全新安裝唔會有。

---

## 22. 深入閱讀

| 文件 | 內容 |
|---|---|
| [README](../../README.md) | OpenHelm 係咩、能力清單、快速開始 |
| [docs/INSTALL.md](../INSTALL.md) | 單一 binary 與 Docker 安裝、反向代理／TLS、環境變數、升級 |
| [docs/MIGRATION.md](../MIGRATION.md) | `openhelm-migrate` 舊資料遷移手冊 |
| [docs/leaflet](../leaflet/) | 單張（A4 PDF + PNG）—— English 與 繁體中文（香港） |
| [LICENSE](../../LICENSE) | GNU Affero General Public License v3.0 |

伺服器自我描述 API：`/api-docs`（HTML）與 `/api-docs/openapi.json`（OpenAPI 3）。

---

## 23. 呢啲截圖係點樣產生

* 示範資料（*Apollo Platform Modernisation*）係透過公開 REST API 寫入一個用完即棄嘅資料庫 —— 三個專案（其中一個
  係子專案）、六位團隊成員連直屬上司鏈、兩條審批關卡（單級與兩級）、31 個工作包（連階層、日期、故事點、關聯）、
  一個進行中 Sprint 連燃盡圖、兩個看板（一個狀態驅動、一個自由 Kanban 連 WIP 上限）、四個 Wiki 頁（其中一頁有兩個
  修訂）、六條工時記錄、兩個附件。
* 每個畫面用 headless Chrome 在 1440×900 擷取，一次介面語言設 English、一次設 繁體中文（香港）。冇任何模擬或事後改圖。
* 第三方組件庫在未設定 license key 時會顯示嘅「Invalid PrimeUI License」標籤，在呢批截圖用一條 CSS 規則隱藏
  （`#p-license-host{display:none}`）；你自己嘅部署唔會隱藏 —— 見到就請設定 license key。
