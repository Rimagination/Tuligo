# Tuligo · 实景资产与混合盲测

实景资产可以独立用于摄影级交付。只有要求实拍混测时，再执行后半部分的冻结与混排。旧项目默认保持原配方。照片由用户提供或选取可追溯且获准使用的来源。对外送审只在用户授权对应模型和图片后进行。外部评审按需读 [双模型盲评](visual-loop.md)。

## 出图

在任意目录调用 Tuligo。P 是 tuligo build 已经验收的矩形柱廊花园，NEW 为独立新目录。先核对场地比例、植被区、两台相机及既有合同。其他形制要重新定义种植和材料分组。

```powershell
tuligo assets field43 --verify --limit 64
tuligo photo P DRAFT --levels 4 --profile park
tuligo photo P NEW --levels 4 --profile park --full
```

单次模式不调用外部模型。出图采用 Rust 光追和既有材质绑定。使用 --profile park 可以在 tuligo refine 的开发轮启用同样的实景资产。不要用最终盲测的对照照片指导逐轮挑图。最终封存前检查原尺寸、树木遮挡、地界和光线方向。

- 资产保存在 assets/field43。catalog.json 管理本地文件与摘要，origins.json 记录原始文件和派生 glTF 的关系。7 组植物共 29 个原始形态，蕨类来自扫描素材，其他包含摄影辅助建模和人工建模。保留网格、UV、法线与漫反射，通过原始节点变换和根部定位实例化。草、花、灌木按场地分区。植株中心避开建筑和步道，两侧叶片允许有自然探出。
- 预制石材、白色灰泥、大理石等 PBR 资产附带颜色、OpenGL 法线和粗糙度。非金属通道恒为零。依据构件位置、相对地坪高度、雨痕噪声和近地飞溅衰减改变色泽和粗糙度。属于程序化外观近似，不能用于耐久性计算或材料鉴定。
- HDR 环境以线性辐射值参与直接照明、反弹和背景。以峰值确定太阳方向，绕竖轴旋转并对齐方位角，太阳高度由全景本身决定。field_env 支持 ballawley_park、pretoria_gardens 和 kloofendal_48d_partly_cloudy_puresky。field_sky 与 field_sun 独立控制天空及高亮太阳贡献。选用有树景的全景时检查远近比例。引用照明实测源，并披露与项目地点的差异。
- 相机和建筑等工程约束仍由 appearance.locked 和 check_variant 校验。最终候选和上一版均使用原 PNG，禁止将真实照片贴到建筑上。无需安装桌面建模器。

## 冻结与混排

对照设计用两个固定机位，每个机位各一幅历史图、一幅新图和两张实拍。优先选择同一建筑、相近取景、足够分辨率、可独立核对的摄影作品。保留真实的物件、布景和天气区别。核查作者、许可及拍摄来源。不得以模型评分作为挑选依据。不同来源的数字处理历史不一定相同。

准备一个八行对象构成的 JSON 数组。每项含 file（相对配置文件）、group（previous、candidate、photo）、view（Front 或 Corner）。所有实拍还须有 author、page、license、license_url。先生成一次本地测试集，再封存 key.json。需要已编译的 proofs，运行上面的出图命令会准备它。

```powershell
tuligo trial TRIAL --prepare config.json
tuligo trial TRIAL --authorize-reviews
tuligo trial TRIAL --verify-only
```

所有输入走同一中心裁框、Lanczos3 缩放和质量 96 JPEG 编码，只缩小不放大。源渲染为 8 比 5 时保持完整。核对裁框没有切掉关键部分。每次评审只提供一张匿名样本，独立会话创建临时副本，禁止携带答案或相邻画面。回执绑定提示、图像和模型，失败时单列，禁止重抽已有判断。离线验证无需外部客户端。

新旧各 2 张，实拍 4 张，合计 16 份有效判断。分别列出正确、误判与难分辨。分母包括难分辨。strict_uncertain 仅统计双模型对两个新视角都选难分辨的情况，误认实拍另列。该字段不影响成图验收。不同类别的计时应合并并发区间，Luna 缓存已包含在输入，Credits 不折算为 Token。一次小样本试验不能推断一般观众辨识率。

